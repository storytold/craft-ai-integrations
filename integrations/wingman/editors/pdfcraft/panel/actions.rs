use super::*;

impl PdfHost<'_> {
    pub(super) fn dispatch(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        if self.app.modal_open() {
            return Err("Finish the open PDF dialog first".into());
        }
        let (a, _) = TOOLS.iter().find(|(a, _)| a.id.replace('.', "_") == name).ok_or("Unknown PDF tool")?;
        a.validate(args)?;
        let (view, id) = self.app.active_ids().ok_or("No PDF is active")?;
        if self.app.has_unsaved_typing(view)
            && !matches!(a.id, "pdf.overview" | "pdf.attachment" | "page.read" | "page.findText" | "page.comments" | "bookmark.list")
        {
            return Err("Finish or cancel the active PDF text edit first".into());
        }
        let doc = self.app.session.get(id).ok_or("The document closed")?;
        if a.id == "pdf.overview" {
            return self.reference("document").ok_or_else(|| "No active PDF".into());
        }
        if a.id == "pdf.attachment" {
            return Ok(self.app.wingman_files.info(id));
        }
        if matches!(a.id, "bookmark.rename" | "bookmark.delete") {
            let path = args["path"]
                .as_array()
                .filter(|v| !v.is_empty())
                .ok_or("Supply a bookmark path")?
                .iter()
                .map(|n| n.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("Invalid bookmark path"))
                .collect::<Result<Vec<_>, _>>()?;
            return self.apply(if a.id == "bookmark.delete" {
                Edit::DeleteBookmark { path }
            } else {
                Edit::RenameBookmark { path, title: args["title"].as_str().unwrap_or_default().into() }
            });
        }
        if a.id == "form.fields" {
            doc.check_copying().map_err(|e| e.to_string())?;
            let start = args["start"].as_u64().unwrap_or(0) as usize;
            return Ok(
                json!({"fields":doc.info.fields.iter().skip(start).take(32).map(|f|json!({"name":f.name,"kind":format!("{:?}",f.kind),"page":f.page.map(|p|p+1),"rect":f.rect})).collect::<Vec<_>>(),"total":doc.info.fields.len()}),
            );
        }
        if matches!(a.id, "page.mergeAttachment" | "page.insertBlank" | "form.fillText" | "form.check") {
            let edit = if matches!(a.id, "form.fillText" | "form.check") {
                let name = args["name"].as_str().ok_or("Missing field name")?.to_owned();
                if !doc.info.fields.iter().any(|f| f.name == name) {
                    return Err("Unknown form field.".into());
                }
                let value = if a.id == "form.check" {
                    pdfcraft_engine::FieldValue::Check(args["checked"].as_bool().ok_or("Expected a boolean")?)
                } else {
                    pdfcraft_engine::FieldValue::Text(args["text"].as_str().unwrap_or_default().into())
                };
                Edit::SetFieldValue { name, value }
            } else {
                let at = args["before"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|n| n.checked_sub(1))
                    .filter(|n| *n <= doc.info.pages.len())
                    .ok_or("Specify a position from 1 to pageCount+1")?;
                if a.id == "page.insertBlank" {
                    let width = args["width"].as_f64().ok_or("Missing width")?;
                    let height = args["height"].as_f64().ok_or("Missing height")?;
                    if ![width, height].iter().all(|x| (1.0..=14400.).contains(x)) {
                        return Err("Use page dimensions of 1–14400 points.".into());
                    }
                    Edit::InsertBlankPage { at, width, height }
                } else {
                    let (name, bytes, count) = self.app.wingman_files.source(id, true)?;
                    let pages = args
                        .get("pages")
                        .map(|v| {
                            let list = v.as_array().filter(|l| !l.is_empty()).ok_or("Specify at least one source page")?;
                            list.iter()
                                .map(|n| {
                                    n.as_u64()
                                        .and_then(|n| usize::try_from(n).ok())
                                        .and_then(|n| n.checked_sub(1))
                                        .filter(|n| *n < count.unwrap_or(0))
                                        .ok_or("Source page does not exist")
                                })
                                .collect::<Result<Vec<_>, _>>()
                        })
                        .transpose()?;
                    Edit::InsertPagesFrom { name: name.to_owned(), bytes, pages, at, field_conflicts: Default::default() }
                }
            };
            return self.apply(edit);
        }

        if a.id == "bookmark.list" {
            doc.check_copying().map_err(|e| e.to_string())?;
            let start = args["start"].as_u64().unwrap_or(0) as usize;
            let b = self.app.session.bookmark_page(id, start, 32).ok_or("No bookmarks available")?;
            let rows = b.rows.iter().map(|r| json!({"title":r.title,"path":r.path,"page":r.page.map(|p|p+1)})).collect::<Vec<_>>();
            return Ok(json!({"bookmarks":rows,"next":b.next,"truncated":b.truncated}));
        }
        let page = args["page"].as_u64().and_then(|i| usize::try_from(i).ok()).and_then(|i| i.checked_sub(1)).ok_or("Pages start at 1")?;
        let info = doc.info.pages.get(page).ok_or("Page out of range")?;
        let start = args["start"].as_u64().unwrap_or(0) as usize;
        let get_text = || args["text"].as_str().ok_or("Missing text").map(str::to_owned);
        let index = args["index"].as_u64().unwrap_or(0) as usize;
        let edit = match a.id {
            "page.crop" => Edit::SetPageBox {
                pages: vec![page],
                which: pdfcraft_engine::PageBox::Crop,
                spec: pdfcraft_engine::BoxSpec::Rect(checked_box(&args["rect"], info.crop.map(f64::from))?),
            },
            "page.resetCrop" => Edit::SetPageBox { pages: vec![page], which: pdfcraft_engine::PageBox::Crop, spec: pdfcraft_engine::BoxSpec::Remove },
            "comment.status" => Edit::SetAnnotationStatus {
                page,
                index,
                author: self.app.comment_prefs.author.clone(),
                state: match args["status"].as_str() {
                    Some("accepted") => pdfcraft_engine::ReviewState::Accepted,
                    Some("rejected") => pdfcraft_engine::ReviewState::Rejected,
                    Some("cancelled") => pdfcraft_engine::ReviewState::Cancelled,
                    Some("completed") => pdfcraft_engine::ReviewState::Completed,
                    Some("none") => pdfcraft_engine::ReviewState::None,
                    _ => return Err("Unknown review state".into()),
                },
            },
            "comment.draw" => {
                let rect = checked_box(&args["rect"], info.crop.map(f64::from))?;
                let [l, b, r, t] = rect;
                let quads = vec![[l, t, r, t, l, b, r, b]];
                let (shape, tool) = match args["kind"].as_str() {
                    Some("rectangle") => (Shape::Rectangle { rect }, CommentTool::Rectangle),
                    Some("oval") => (Shape::Oval { rect }, CommentTool::Oval),
                    Some("text") => (Shape::TextBox { rect, font_size: 12. }, CommentTool::TextBox),
                    Some("highlight") => (Shape::TextMarkup { kind: pdfcraft_engine::Markup::Highlight, quads }, CommentTool::Highlight),
                    Some("underline") => (Shape::TextMarkup { kind: pdfcraft_engine::Markup::Underline, quads }, CommentTool::Underline),
                    Some("strikeout") => (Shape::TextMarkup { kind: pdfcraft_engine::Markup::StrikeOut, quads }, CommentTool::StrikeOut),
                    _ => return Err("Unknown annotation kind".into()),
                };
                Edit::AddAnnotation(NewAnnotation {
                    page,
                    shape,
                    style: self.app.comment_prefs.style(tool),
                    contents: args["text"].as_str().unwrap_or_default().into(),
                    author: self.app.comment_prefs.author.clone(),
                })
            }
            "page.delete" => {
                if doc.info.pages.len() < 2 {
                    return Err("Cannot delete the only page.".into());
                }
                Edit::DeletePages { pages: vec![page] }
            }
            "page.sourceObjects" => {
                doc.check_copying().map_err(|e| e.to_string())?;
                let kind = match args["kind"].as_str() {
                    Some("text") => pdfcraft_engine::ObjectKind::Text,
                    Some("image") => pdfcraft_engine::ObjectKind::Image,
                    _ => return Err("Choose text or image".into()),
                };
                let objects = doc.editable_objects(page)?;
                let items = objects.iter().filter(|o| o.target.kind == kind);
                let total = items.clone().count();
                let rows=items.skip(start).take(16).map(|o|json!({"index":o.target.index,"rect":o.rect,"kind":o.content_type,"preview":o.text.as_deref().map(|s|s.chars().take(1024).collect::<String>()),"truncated":o.text.as_ref().is_some_and(|s|s.chars().nth(1024).is_some())})).collect::<Vec<_>>();
                return Ok(json!({"items":rows,"total":total,"next":(start.saturating_add(16)<total).then_some(start.saturating_add(16))}));
            }
            "page.editBlock" => {
                doc.check_copying().map_err(|e| e.to_string())?;
                if !doc.editable_objects(page)?.iter().any(|o| o.target.kind == pdfcraft_engine::ObjectKind::Text && o.target.index == index) {
                    return Err("Unknown source text block".into());
                }
                let blocks = doc.text_blocks(page);
                let b = blocks.get(index).ok_or("Unknown source text block")?;
                let find = args["find"].as_str().filter(|s| !s.is_empty()).ok_or("Provide a unique, nonempty source fragment")?;
                if b.editor_text.find(find).is_none() || b.editor_text.find(find) != b.editor_text.rfind(find) {
                    return Err("Fragment must occur exactly once in the text block".into());
                }
                Edit::EditTextBlock { page, block: index, text: b.editor_text.replacen(find, &get_text()?, 1), style: Default::default() }
            }
            "page.editImage" => {
                use pdfcraft_engine::ImageEdit;
                if !doc.editable_objects(page)?.iter().any(|o| o.target.kind == pdfcraft_engine::ObjectKind::Image && o.target.index == index) {
                    return Err("Unknown source image".into());
                }
                let change = match args["mode"].as_str() {
                    Some("move") => ImageEdit::Move(checked_box(&args["rect"], info.crop.map(f64::from))?),
                    Some("crop") => ImageEdit::Crop(checked_box(&args["rect"], info.crop.map(f64::from))?),
                    Some("rotate") => {
                        ImageEdit::RotateBy(args["degrees"].as_f64().filter(|x| x.abs() <= 360.).ok_or("Specify rotation within one full turn")?)
                    }
                    Some("flipHorizontal") => ImageEdit::Flip { horizontal: true },
                    Some("flipVertical") => ImageEdit::Flip { horizontal: false },
                    Some("replace") => {
                        let (name, bytes, _) = self.app.wingman_files.source(id, false)?;
                        ImageEdit::Replace { name: name.into(), bytes }
                    }
                    _ => return Err("Unknown image edit".into()),
                };
                Edit::EditPageImage { page, index, change }
            }
            "page.updateContent" => {
                let item = doc.added().iter().filter(|i| i.page == page).nth(index).ok_or("Unknown added object")?;
                let rect = args.get("rect").map(|v| checked_box(v, [0., 0., f64::from(info.width), f64::from(info.height)])).transpose()?;
                let mut content = rect.map_or_else(|| item.content.clone(), |r| item.content.with_rect(r));
                if let Some(s) = args["text"].as_str() {
                    let pdfcraft_engine::AddedContent::Text(t) = &mut content else { return Err("Image has no text".into()) };
                    t.aligns = pdfcraft_engine::paragraph_align::remap(&t.text, s, &t.aligns);
                    t.text = s.into();
                } else if rect.is_none() {
                    return Err("Provide text or a new box".into());
                }
                Edit::UpdateContent { page, index, content }
            }
            "page.content" => {
                doc.check_copying().map_err(|e| e.to_string())?;
                let items = doc.added().iter().filter(|it| it.page == page);
                let total = items.clone().count();
                let rows=items.enumerate().skip(start).take(32).map(|(i,it)|json!({"index":i,"rect":it.content.rect(),"kind":match &it.content{pdfcraft_engine::AddedContent::Text(_)=>"text",_=>"image"}})).collect::<Vec<_>>();
                return Ok(json!({"items":rows,"total":total,"next":(start.saturating_add(32)<total).then_some(start.saturating_add(32))}));
            }
            "page.addImage" | "page.replaceImage" => {
                let (name, bytes, _) = self.app.wingman_files.source(id, false)?;
                if a.id == "page.replaceImage" {
                    Edit::ReplaceImage { page, index, name: name.into(), bytes }
                } else {
                    let rect = args.get("rect").map(|v| checked_box(v, [0., 0., f64::from(info.width), f64::from(info.height)])).transpose()?;
                    Edit::AddImage { page, rect, name: name.into(), bytes }
                }
            }
            "page.addText" => {
                let rect = checked_box(&args["rect"], [0., 0., f64::from(info.width), f64::from(info.height)])?;
                let size = args["size"].as_f64().unwrap_or(12.);
                if !(1.0..=512.).contains(&size) {
                    return Err("Use a type size from 1 to 512 pt.".into());
                }
                let align = match args["align"].as_str().unwrap_or("left") {
                    "left" => pdfcraft_engine::TextAlign::Left,
                    "right" => pdfcraft_engine::TextAlign::Right,
                    "center" => pdfcraft_engine::TextAlign::Center,
                    "justify" => pdfcraft_engine::TextAlign::Justify,
                    _ => return Err("Unknown text alignment".into()),
                };
                Edit::AddText {
                    page,
                    text: pdfcraft_engine::AddedText {
                        rect,
                        text: get_text()?,
                        size,
                        align,
                        bold: args["bold"].as_bool().unwrap_or(false),
                        italic: args["italic"].as_bool().unwrap_or(false),
                        ..Default::default()
                    },
                }
            }
            "page.deleteContent" => Edit::DeleteContent { page, index },
            "form.add" => {
                let rect = checked_box(&args["rect"], info.crop.map(f64::from))?;
                let kind = match args["kind"].as_str() {
                    Some("text") => pdfcraft_engine::NewField::Text { multiline: false },
                    Some("multiline") => pdfcraft_engine::NewField::Text { multiline: true },
                    Some("checkbox") => pdfcraft_engine::NewField::CheckBox,
                    _ => return Err("Use text, multiline or checkbox".into()),
                };
                Edit::AddField { page, rect, kind, name: Some(args["name"].as_str().ok_or("Missing field name")?.into()) }
            }
            "comment.delete" => Edit::DeleteAnnotation { page, index },

            "page.read" | "page.findText" => {
                doc.check_copying().map_err(|e| e.to_string())?;
                let text = if let Some(cached) = self.app.views[view].session.texts.get(&page) {
                    cached.plain_text()
                } else {
                    let source = doc.export_source();
                    pdfcraft_render::PageRenderer::new(source.bytes, source.config).filtered_text(page, Default::default())?.plain_text()
                };
                if a.id == "page.findText" {
                    let query =
                        args["query"].as_str().filter(|q| !q.trim().is_empty() && q.len() <= 1024).ok_or("Use 1–1024 bytes of search text")?;
                    let mut hits = pdfcraft_render::text::find_in_text(
                        &text,
                        query,
                        args["caseSensitive"].as_bool().unwrap_or(false),
                        args["wholeWords"].as_bool().unwrap_or(false),
                        33,
                    );
                    let more = hits.len() > 32;
                    hits.truncate(32);
                    let matches = hits
                        .into_iter()
                        .map(|r| {
                            let from = text.ceil_char_boundary(r.start.saturating_sub(64));
                            let to = text.floor_char_boundary(r.end.saturating_add(64).min(r.start.saturating_add(384)).min(text.len()));
                            json!({"byteStart":r.start,"byteEnd":r.end,"snippet":text.get(from..to).unwrap_or_default()})
                        })
                        .collect::<Vec<_>>();
                    return Ok(json!({"page":page+1,"matches":matches,"more":more}));
                }
                let start_char = args["startChar"].as_u64().unwrap_or(0) as usize;
                let chunk = page_text::read(&text, start, start_char)?;
                return Ok(json!({"page":page+1,"crop":info.crop,"rotation":info.rotation,"lines":chunk.lines,
                    "totalLines":chunk.total,"next":chunk.next.map(|c| c.0),"nextChar":chunk.next.map(|c| c.1)}));
            }
            "page.comments" => return comments::page(doc, page, start, args),
            "comment.create" => {
                let x = args["x"].as_f64().ok_or("Expected x")?;
                let y = args["y"].as_f64().ok_or("Expected y")?;
                let [x0, y0, x1, y1] = info.crop.map(f64::from);
                if !(x0..=x1).contains(&x) || !(y0..=y1).contains(&y) {
                    return Err("Note falls outside the page crop box".into());
                }
                Edit::AddAnnotation(NewAnnotation {
                    page,
                    shape: Shape::Note { at: [x, y], icon: NoteIcon::Comment },
                    style: self.app.comment_prefs.style(CommentTool::Note),
                    contents: get_text()?,
                    author: self.app.comment_prefs.author.clone(),
                })
            }
            "comment.edit" => Edit::SetAnnotationContents { page, index, text: get_text()? },
            "comment.reply" => Edit::ReplyToAnnotation { page, index, text: get_text()?, author: self.app.comment_prefs.author.clone() },
            "bookmark.add" => Edit::AddBookmark {
                parent: vec![],
                index: doc.info.outline.len(),
                title: args["title"].as_str().ok_or("Missing title")?.into(),
                page,
                left: None,
                top: None,
            },
            "page.rotate" => {
                let degrees = args["degrees"].as_i64().ok_or("Expected integer degrees")?;
                if !matches!(degrees, 90 | 180 | 270) {
                    return Err("Use 90, 180 or 270 degrees clockwise".into());
                }
                Edit::RotatePages { pages: vec![page], degrees }
            }
            "page.duplicate" => Edit::DuplicatePages { pages: vec![page], at: Some(page + 1) },
            "page.move" => {
                let before = args["before"]
                    .as_u64()
                    .and_then(|i| usize::try_from(i).ok())
                    .and_then(|i| i.checked_sub(1))
                    .filter(|i| *i <= doc.info.pages.len())
                    .ok_or("Invalid destination page")?;
                // The engine expects an insertion index after taking out the moving page.
                let to = before - usize::from(page < before);
                Edit::MovePages { pages: vec![page], to }
            }
            _ => return Err("Unknown PDF operation".into()),
        };
        self.apply(edit)
    }
}
