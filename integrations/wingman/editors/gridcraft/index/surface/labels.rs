use super::{Expr, Vars, path, resolve};

// Follow the widget's Response binding rather than an unrelated caption with the same spelling.
pub(super) fn widget_label(e: &Expr, vars: &Vars, depth: u8) -> Option<String> {
    if depth > 12 {
        return None;
    }
    let next = |e: &Expr| widget_label(e, vars, depth + 1);
    match e {
        Expr::Path(_) => next(vars.get(&path(e))?),
        Expr::Reference(r) => next(&r.expr),
        Expr::MethodCall(m) if ["add", "add_sized"].contains(&m.method.to_string().as_str()) => next(m.args.last()?),
        Expr::MethodCall(m) if ["button", "small_button", "menu_button"].contains(&m.method.to_string().as_str()) => {
            resolve(m.args.first()?, vars, 0)
        }
        Expr::MethodCall(m) => next(&m.receiver),
        Expr::Call(c) => {
            let k = path(&c.func);
            let i = match k.as_str() {
                "big_button" | "big_split_button" | "small_button" | "small_split_button" | "split_button" => 2,
                "toggle_button" | "icon_button" => 3,
                "new" if matches!(&*c.func,Expr::Path(p) if p.path.segments.iter().any(|s|s.ident=="Button")) => 0,
                "new" if matches!(&*c.func,Expr::Path(p) if p.path.segments.iter().any(|s|s.ident=="Checkbox")) => 1,
                _ => return None,
            };
            let label = resolve(c.args.get(i)?, vars, 0).unwrap_or_default();
            let label = if label.is_empty() { resolve(c.args.get(i + 1)?, vars, 0)? } else { label };
            if k == "new" { Some(label) } else { Some(label.rsplit_once('|').map_or(label.clone(), |(_, text)| text.to_owned())) }
        }
        _ => None,
    }
}

pub(super) fn alternatives(expr: &Expr, vars: &Vars, depth: u8) -> Vec<String> {
    if depth > 12 {
        return Vec::new();
    }
    if let Some(value) = resolve(expr, vars, depth) {
        return vec![value];
    }
    let next = |expr: &Expr| alternatives(expr, vars, depth + 1);
    match expr {
        Expr::If(branch) => {
            let mut labels = tail(&branch.then_branch, vars, depth + 1);
            if let Some((_, other)) = &branch.else_branch {
                labels.extend(next(other));
            }
            labels
        }
        Expr::Match(branch) => branch.arms.iter().flat_map(|arm| next(&arm.body)).collect(),
        Expr::Block(block) => tail(&block.block, vars, depth + 1),
        Expr::Paren(value) => next(&value.expr),
        Expr::Reference(value) => next(&value.expr),
        Expr::Path(path) => path.path.segments.last().and_then(|name| vars.get(&name.ident.to_string())).map(next).unwrap_or_default(),
        Expr::MethodCall(call) if call.method == "tr" => call
            .args
            .first()
            .map(next)
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.rsplit_once('|').map_or(s.clone(), |(_, label)| label.to_owned()))
            .collect(),
        _ => Vec::new(),
    }
}

fn tail(block: &syn::Block, vars: &Vars, depth: u8) -> Vec<String> {
    match block.stmts.last() {
        Some(syn::Stmt::Expr(expr, None)) => alternatives(expr, vars, depth),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conditional_captions_are_discoverable_without_rewriting_literal_pipes() {
        let vars = Vars::new();
        let expr = syn::parse_str(r#"if image { "Send image" } else if mcp { "Allow call" } else { "Apply edit" }"#).unwrap();
        assert_eq!(alternatives(&expr, &vars, 0), ["Send image", "Allow call", "Apply edit"]);
        let expr = syn::parse_str(r#"language.tr("Page Layout|Orientation")"#).unwrap();
        assert_eq!(alternatives(&expr, &vars, 0), ["Orientation"]);
        let expr = syn::parse_str(r#""literal|label""#).unwrap();
        assert_eq!(alternatives(&expr, &vars, 0), ["literal|label"]);
        let expr = syn::parse_str(r#"big_button(ui, icon, "Page Layout|Orientation", "tip", true)"#).unwrap();
        assert_eq!(widget_label(&expr, &vars, 0).as_deref(), Some("Orientation"));
    }
}
