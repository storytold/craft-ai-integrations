use craft_ai_agents::wingman::commands::Action;

pub(super) const TOOLS: &[(Action, &str)] = &[
    (
        Action::new("page.crop", "Organize", true, "page:index rect:rect"),
        "Crop to a rectangle inside the current crop, using PDF user-space [left,bottom,right,top].",
    ),
    (Action::new("page.resetCrop", "Organize", true, "page:index"), "Reset this page's crop to its inherited bounds."),
    (Action::new("bookmark.rename", "Bookmarks", true, "path:ids title:string"), "Rename a bookmark using the path returned by bookmark_list."),
    (Action::new("bookmark.delete", "Bookmarks", true, "path:ids"), "Delete a bookmark and its children using its outline path."),
    (
        Action::new("comment.draw", "Comments", true, "page:index rect:rect kind:string text?:text"),
        "Draw an oval, rectangle, highlight, underline, strikeout or text box at PDF user-space bounds.",
    ),
    (
        Action::new("comment.status", "Comments", true, "page:index index:index status:string"),
        "Set a review state: accepted, rejected, cancelled, completed or none.",
    ),
    (
        Action::new("pdf.attachment", "Document", false, ""),
        "Describe the attached PDF or picture by name, type and page count. No path or file bytes are sent.",
    ),
    (
        Action::new("page.mergeAttachment", "Organize", true, "before:index pages?:ids"),
        "Insert an attached PDF before the 1-based destination page; pageCount+1 appends. Optional source page numbers are 1-based, in the requested order. Existing bookmarks and fields use native merge rules.",
    ),
    (
        Action::new("page.insertBlank", "Organize", true, "before:index width:number height:number"),
        "Insert a blank page at a one-based slot (pageCount+1 appends); dimensions in points.",
    ),
    (Action::new("page.delete", "Organize", true, "page:index"), "Delete one page. Cannot delete the only page."),
    (
        Action::new("page.addImage", "Content", true, "page:index rect?:rect"),
        "Place the attached image on a page. Rect is [left,top,right,bottom] in displayed page points (y down); omit it to center the image at its natural size.",
    ),
    (
        Action::new("page.addText", "Content", true, "page:index rect:rect text:text size?:number bold?:boolean italic?:boolean align?:string"),
        "Add editable text. Rect is [left,top,right,bottom] in displayed points, y down; align is left, center, right or justify.",
    ),
    (
        Action::new("page.content", "Content", false, "page:index start?:index"),
        "Inspect the page's added text and image objects, their zero-based indices and display-space boxes.",
    ),
    (
        Action::new("page.sourceObjects", "Content", false, "page:index kind:string start?:index"),
        "List source text blocks or source images (kind: text/image), with indices and PDF user-space boxes.",
    ),
    (
        Action::new("page.editBlock", "Content", true, "page:index index:index find:string text:text"),
        "Replace a unique verbatim fragment inside an original text block. The rest of its text is preserved.",
    ),
    (
        Action::new("page.editImage", "Content", true, "page:index index:index mode:string rect?:rect degrees?:number"),
        "Edit an original image: move, crop (PDF user-space box), rotate (degrees clockwise), flipHorizontal, flipVertical or replace with attachment.",
    ),
    (
        Action::new("page.updateContent", "Content", true, "page:index index:index rect?:rect text?:text"),
        "Move/resize an added text or image object in displayed points, or replace added text keeping its style.",
    ),
    (Action::new("page.deleteContent", "Content", true, "page:index index:index"), "Remove an added text or image item revealed by page_content."),
    (
        Action::new("page.replaceImage", "Content", true, "page:index index:index"),
        "Replace an added image with the attached image while preserving its placement.",
    ),
    (Action::new("comment.delete", "Comments", true, "page:index index:index"), "Delete a comment at its zero-based annotation index."),
    (Action::new("form.fields", "Forms", false, "start?:index"), "List form fields and their one-based page, kind and name."),
    (
        Action::new("form.add", "Forms", true, "page:index rect:rect kind:string name:string"),
        "Add text, multiline or checkbox field in PDF user-space [left,bottom,right,top] points.",
    ),
    (Action::new("form.fillText", "Forms", true, "name:string text:text"), "Fill a named text form field."),
    (Action::new("form.check", "Forms", true, "name:string checked:boolean"), "Set a named checkbox on or off."),
    (Action::new("pdf.overview", "Document", false, ""), "Read the PDF name, page count, active page, and editing permissions."),
    (
        Action::new("page.findText", "Document", false, "page:index query:string caseSensitive?:boolean wholeWords?:boolean"),
        "Find text on one page using the native Find rules. Returns up to 32 matches with UTF-8 byte ranges and snippets; no OCR or edits.",
    ),
    (
        Action::new("page.read", "Document", false, "page:index start?:index startChar?:index"),
        "Read selectable text and the crop box from a 1-based page. Continue with next as start (line) and nextChar as startChar (Unicode character), both 0-based. For scans, use inspect_visual on the page.",
    ),
    (
        Action::new("page.comments", "Comments", false, "page:index start?:index startChar?:index"),
        "Read annotations within 48 KiB (1-based page, 0-based list offset). Each returned index targets the native annotation. Pass continue fields unchanged; startChar continues a long annotation before advancing.",
    ),
    (
        Action::new("comment.create", "Comments", true, "page:index x:number y:number text:text"),
        "Add a sticky note at (x,y) inside the page crop box, in PDF user space (origin bottom-left, y increases upwards); use page_read for page geometry.",
    ),
    (
        Action::new("comment.edit", "Comments", true, "page:index index:index text:text"),
        "Set the contents of an existing annotation (1-based page and 0-based annotation index).",
    ),
    (
        Action::new("comment.reply", "Comments", true, "page:index index:index text:text"),
        "Reply to an existing annotation under the configured author (1-based page and 0-based annotation index).",
    ),
    (
        Action::new("bookmark.add", "Bookmarks", true, "page:index title:string"),
        "Add a top-level bookmark after the existing bookmarks, targeting the 1-based page.",
    ),
    (Action::new("page.rotate", "Organize", true, "page:index degrees:integer"), "Rotate one 1-based page clockwise 90, 180, or 270 degrees."),
    (Action::new("page.duplicate", "Organize", true, "page:index"), "Duplicate one 1-based page immediately after the original."),
    (
        Action::new("page.move", "Organize", true, "page:index before:index"),
        "Move one 1-based page before the named 1-based page; count+1 means the end.",
    ),
    (
        Action::new("bookmark.list", "Bookmarks", false, "start?:index"),
        "List 32 bookmarks in outline order with their destination pages and a continuation offset.",
    ),
];
