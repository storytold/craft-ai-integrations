use super::settings::Host;
use super::{Agent, Arc, HashMap, Protocol, Task, Value, bytes, client, decode, send, settings, spawn};
type Listings = (Vec<Agent>, Vec<String>);
const CATALOG_LIMIT: usize = 2 * 1024 * 1024;

type ModelList = Vec<(String, Option<u32>)>;

pub(super) fn merge_alias_limits(protocol: Protocol, models: ModelList) -> ModelList {
    let mut seen = HashMap::<String, usize>::new();
    let mut combined = ModelList::new();
    for (id, cap) in models {
        let key = protocol.model_key(&id);
        if let Some(&index) = seen.get(key) {
            let old = &mut combined[index].1;
            *old = (*old).into_iter().chain(cap).min();
        } else {
            seen.insert(key.to_owned(), combined.len());
            combined.push((key.to_owned(), cap));
        }
    }
    combined
}
#[derive(Clone)]
pub(super) struct LastListing {
    config: [u8; 32],
    account: [u8; 32],
    protocol: Protocol,
    endpoint: String,
    models: Arc<ModelList>,
}
pub(super) type ListingCache = HashMap<String, LastListing>;
pub struct Discovery {
    task: Task<(Listings, ListingCache)>,
    ctx: egui::Context,
    key: egui::Id,
}
impl Discovery {
    pub fn poll(&mut self) -> Option<Result<Listings, String>> {
        self.task.poll().map(|result| {
            result.map(|(listing, cache)| {
                self.ctx.data_mut(|d| d.insert_temp(self.key, cache));
                listing
            })
        })
    }
}
// Only serving limits belong here. Training context and output-token limits
// do not describe the current slot (notably when a server splits its KV pool).
pub(super) fn served_context(model: &Value) -> Option<u32> {
    [&model["max_model_len"], &model["context_length"], &model["meta"]["n_ctx"]]
        .into_iter()
        .filter_map(|v| u32::try_from(v.as_u64()?).ok().filter(|n| *n > 0))
        .min()
}

async fn list(h: &Host) -> Result<ModelList, String> {
    let a = &h.template;
    let native = a.protocol == Protocol::Ollama;
    let url = format!("{}/{}", a.endpoint, if native { "api/tags" } else { "models" });
    let entries = decode(&bytes(send(&client(a)?, a, &url, None).await?, CATALOG_LIMIT).await?)?;
    parse_listing(&entries, native)
}

pub(super) fn parse_listing(entries: &Value, native: bool) -> Result<ModelList, String> {
    let models = entries[if native { "models" } else { "data" }].as_array().ok_or("Provider returned no model list.")?;
    if models.len() > 2048 {
        return Err("Provider advertised more than 2048 models.".into());
    }
    let usable: ModelList = models
        .iter()
        .filter_map(|v| {
            let id = v[if native { "name" } else { "id" }].as_str().filter(|n| !n.is_empty() && n.len() <= 512)?;
            Some((id.to_owned(), served_context(v)))
        })
        .collect();
    if !models.is_empty() && usable.is_empty() {
        return Err("Provider returned no valid model records.".into());
    }
    Ok(usable)
}
pub(super) fn reconcile_listing(
    host: &Host,
    reply: Result<ModelList, String>,
    old: &ListingCache,
    cache: &mut ListingCache,
    declared: &mut Vec<Agent>,
    issues: &mut Vec<String>,
) {
    let template = &host.template;
    let name = &template.provider;
    let listing = match reply {
        Ok(models) => LastListing {
            config: host.config_digest,
            account: template.credential_identity,
            protocol: template.protocol,
            endpoint: template.endpoint.clone(),
            models: Arc::new(merge_alias_limits(template.protocol, models)),
        },
        Err(e) => {
            let previous = old.get(name).filter(|c| {
                c.config == host.config_digest
                    && c.account == template.credential_identity
                    && c.protocol == template.protocol
                    && c.endpoint == template.endpoint
            });
            issues.push(if previous.is_some() { format!("{name}: {e} Keeping the last model list.") } else { format!("{name}: {e}") });
            let Some(previous) = previous else { return };
            previous.clone()
        }
    };
    for (id, limit) in listing.models.iter() {
        let mut existing = declared.iter_mut().filter(|a| a.provider == *name && a.matches_model(id)).peekable();
        if existing.peek().is_some() {
            for a in existing {
                a.reported_context = *limit;
                context_notice(a, name, id, issues);
            }
        } else {
            let mut a = template.clone();
            a.name.clone_from(id);
            a.model.clone_from(id);
            a.reported_context = *limit;
            context_notice(&a, name, id, issues);
            declared.push(a);
        }
    }
    cache.insert(name.clone(), listing);
}

fn context_notice(agent: &Agent, name: &str, id: &str, issues: &mut Vec<String>) {
    if agent.context_tokens() <= 1 || agent.input_token_budget() == 0 {
        issues.push(format!("{name} / {id}: the served window leaves no room for input and output."));
    } else if agent.output_limit() != agent.max_output_tokens
        && let Some(reserve) = agent.output_limit()
    {
        issues.push(format!("{name} / {id}: limiting the reply reserve to {reserve} tokens to fit the served window."));
    }
}
/// Discovery can cap a context budget; it never grants capabilities or changes credentials.
pub fn discover(ctx: egui::Context) -> Result<Discovery, String> {
    let mut catalog = settings::catalog()?;
    let key = egui::Id::unique(("wingman-discovery", ctx.viewport_id()));
    let old = ctx.data(|d| d.get_temp::<ListingCache>(key)).unwrap_or_default();
    let task = spawn(ctx.clone(), async move {
        let mut issues = Vec::new();
        let mut cache = ListingCache::new();
        for h in catalog.hosts.iter().filter(|h| h.discover) {
            reconcile_listing(h, list(h).await, &old, &mut cache, &mut catalog.declared, &mut issues);
        }
        catalog.sort();
        if catalog.declared.is_empty() && issues.is_empty() {
            issues.push(
                if catalog.hosts.iter().any(|h| h.discover) {
                    "The provider returned no models. Load a model on the server, then choose Find models again."
                } else {
                    "No discovery provider is configured. Open JSON, set api_url and auto_discover, save, then choose Find models."
                }
                .into(),
            );
        }
        Ok(((catalog.declared, issues), cache))
    })?;
    Ok(Discovery { task, ctx, key })
}
