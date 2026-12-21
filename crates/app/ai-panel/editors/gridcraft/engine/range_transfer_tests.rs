use super::*;

fn setup() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("sheet.rename", json!({"name":"Input"})).unwrap();
    s
}
fn get(s: &mut Session, sheet: &str, at: &str) -> Json {
    s.execute("cell.get", json!({"sheet":sheet,"cell":at})).unwrap()
}
#[test]
fn cross_sheet_moves_respect_lexical_names_without_hiding_free_names() {
    for (formula, allowed) in
        [("=LET(rate,2,rate*3)", true), ("=LAMBDA(rate,rate*3)(2)", true), ("=LET(other,2,rate*3)", false), ("=LET(rate,rate,rate*3)", false)]
    {
        let mut s = setup();
        s.execute("cell.set", json!({"cell":"A1","input":formula})).unwrap();
        s.execute("home.insertSheet", json!({"name":"Output"})).unwrap();
        s.execute("formulas.defineName", json!({"name":"rate","scope":"Output","refersTo":"9"})).unwrap();
        let before = s.doc().unwrap().wb.clone();
        let result = s.execute(TRANSFER, json!({"sheet":"Input","source":"A1","destinationSheet":"Output","at":"D1","operation":"move"}));
        assert_eq!(result.is_ok(), allowed, "{formula}: {result:?}");
        if allowed {
            assert_eq!(get(&mut s, "Output", "D1")["value"], 6.0);
        } else {
            assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb));
        }
    }
}

#[test]
fn same_sheet_cut_refuses_a_row_dependent_structured_reference_without_defined_names() {
    let mut s = setup();
    s.execute("cell.set", json!({"cell":"B2","input":"=Sales[@Amount]"})).unwrap();
    let before = s.doc().unwrap().wb.clone();
    let err = s.execute(TRANSFER, json!({"sheet":"Input","source":"B2","at":"B3","operation":"move"})).unwrap_err();
    assert!(err.to_string().contains("structured reference"));
    assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb));
}

#[test]
fn overwrite_clears_only_conditional_formats_inside_the_destination() {
    for operation in ["copy", "transpose"] {
        let mut s = setup();
        s.execute("home.conditionalFormat", json!({"range":"E2:E5","rule":{"type":"expression","formula":"E2>5","preset":"lightRedFill"}})).unwrap();
        let before = s.doc().unwrap().wb.sheets[0].cond_formats.clone();
        let request = json!({"sheet":"Input","source":"A1:B1","at":"E2","operation":operation,"overwrite":true});
        let receipt = s.execute(TRANSFER, request).unwrap();
        let dest = RangeRef::parse(receipt["destination"].as_str().unwrap()).unwrap();
        let formats = &s.doc().unwrap().wb.sheets[0].cond_formats;
        let outside = CellRef::parse("E5").unwrap();
        assert!(formats.iter().flat_map(|f| &f.ranges).any(|r| r.contains(outside)));
        assert!(!formats.iter().flat_map(|f| &f.ranges).any(|r| r.intersects(&dest)));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.doc().unwrap().wb.sheets[0].cond_formats, before);
    }
}

#[test]
fn copied_validation_thresholds_transpose_from_the_actual_copied_cells() {
    let mut s = setup();
    s.execute("data.validation", json!({"range":"A1:C2","type":"decimal","formula1":"=B1","formula2":"=$G2"})).unwrap();
    s.execute(TRANSFER, json!({"sheet":"Input","source":"B2:C2","at":"E2","operation":"transpose"})).unwrap();
    for (cell, expected) in [("E2", "E3"), ("E3", "E4")] {
        let dest = RangeRef::parse(cell).unwrap();
        let rule = s.doc().unwrap().wb.sheets[0].validations.iter().find(|r| r.ranges.contains(&dest)).unwrap();
        assert_eq!((rule.f1.as_str(), rule.f2.as_deref()), (expected, Some("$G3")));
    }
}

#[test]
fn whole_axis_copy_includes_validation_only_and_conditional_format_only_extents() {
    let mut s = setup();
    s.execute("cell.set", json!({"cell":"A5","input":"5"})).unwrap();
    s.execute("data.validation", json!({"range":"A10:A12","type":"custom","formula1":"=A10>0"})).unwrap();
    let args = json!({"sheet":"Input","source":"A:A","at":"D5","operation":"copy"});
    let result = s.execute(TRANSFER, args.clone()).unwrap();
    assert_eq!(result["source"], "A5:A12");
    let sh = &s.doc().unwrap().wb.sheets[0];
    assert!(sh.validations.iter().any(|v| v.ranges.contains(&RangeRef::parse("D10:D12").unwrap())));
    s.execute("home.conditionalFormat", json!({"range":"A3:A4","rule":{"type":"expression","formula":"A3>0","preset":"lightRedFill"}})).unwrap();
    assert!(s.execute(TRANSFER, args).unwrap_err().to_string().contains("conditional-format"));
}

#[test]
fn transposed_validation_recovers_after_a_reference_crosses_the_grid_boundary() {
    let mut s = setup();
    s.execute("data.validation", json!({"range":"A2:A3","type":"custom","formula1":"=A1"})).unwrap();
    s.execute(TRANSFER, json!({"sheet":"Input","source":"A2:A3","at":"A4","operation":"transpose"})).unwrap();
    for (cell, expected) in [("A4", "#REF!"), ("B4", "A4")] {
        let area = RangeRef::parse(cell).unwrap();
        let rule = s.doc().unwrap().wb.sheets[0].validations.iter().find(|v| v.ranges.contains(&area)).unwrap();
        assert_eq!(rule.f1, expected);
    }
}

#[test]
fn transposed_whole_row_rule_restarts_on_each_native_paste_tile() {
    let mut s = setup();
    s.execute("data.validation", json!({"range":"B1:C1","type":"custom","formula1":"=2:2"})).unwrap();
    s.execute("edit.copy", json!({"range":"B1:C1"})).unwrap();
    s.execute("selection.set", json!({"range":"G8:G11"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what":"validation","transpose":true})).unwrap();
    for (cell, expected) in [("G8", "H$7:H$1048576"), ("G10", "H$9:H$1048576")] {
        let area = RangeRef::parse(cell).unwrap();
        let rule = s.doc().unwrap().wb.sheets[0].validations.iter().find(|v| v.ranges.contains(&area)).unwrap();
        assert_eq!(rule.f1, expected);
    }
}

#[test]
fn mixed_rules_split_while_representable_anchors_are_shared() {
    let mut s = setup();
    s.execute("data.validation", json!({"range":"A1:A2","type":"custom","formula1":"=$G2"})).unwrap();
    s.execute(TRANSFER, json!({"sheet":"Input","source":"A1:A2","at":"D4","operation":"transpose"})).unwrap();
    for (cell, expected) in [("D4", "$G2"), ("E4", "$G3")] {
        let dest = RangeRef::parse(cell).unwrap();
        let rule = s.doc().unwrap().wb.sheets[0].validations.iter().find(|r| r.ranges.contains(&dest)).unwrap();
        assert_eq!(rule.f1, expected);
    }
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("data.validation", json!({"range":"A1:A2","type":"custom","formula1":"=B1+$G$2"})).unwrap();
    s.execute(TRANSFER, json!({"sheet":"Input","source":"A1:A2","at":"D4","operation":"transpose"})).unwrap();
    let dest = RangeRef::parse("D4:E4").unwrap();
    let rule = s.doc().unwrap().wb.sheets[0].validations.iter().find(|r| r.ranges.contains(&dest)).unwrap();
    assert_eq!(rule.f1, "D5+$G$2");
}

#[test]
fn verbatim_copy_changes_placement_but_not_cell_or_validation_references() {
    for (operation, pasted) in [("copy", "D4:E4"), ("transpose", "D4:D5")] {
        let mut s = setup();
        s.execute("cell.set", json!({"cell":"B2","input":"=A1*$G$2"})).unwrap();
        s.execute("data.validation", json!({"range":"B2:C2","type":"decimal","formula1":"=A1","formula2":"=$G2"})).unwrap();
        let formula = get(&mut s, "Input", "B2")["formula"].clone();
        s.execute(TRANSFER, json!({"sheet":"Input","source":"B2:C2","at":"D4","operation":operation,"keepReferences":true})).unwrap();
        assert_eq!(get(&mut s, "Input", "D4")["formula"], formula);
        let dest = RangeRef::parse(pasted).unwrap();
        let rules = &s.doc().unwrap().wb.sheets[0].validations;
        let copied = rules.iter().find(|r| r.ranges.contains(&dest)).unwrap();
        assert_eq!((copied.f1.as_str(), copied.f2.as_deref()), ("A1", Some("$G2")));
        s.execute("edit.undo", json!({})).unwrap();
        assert!(get(&mut s, "Input", "D4")["formula"].is_null());
        assert_eq!(s.doc().unwrap().wb.sheets[0].validations.len(), 1);
        let before = s.doc().unwrap().wb.clone();
        assert!(s.execute(TRANSFER, json!({"sheet":"Input","source":"B2:C2","at":"D4","operation":"move","keepReferences":true})).is_err());
        assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb));
    }
}

#[test]
fn unrelated_hidden_workbook_names_are_never_disclosed_by_move_guard() {
    let mut s = setup();
    s.execute("cell.set", json!({"cell":"A1","input":"2"})).unwrap();
    s.execute("home.insertSheet", json!({"name":"Output"})).unwrap();
    std::sync::Arc::make_mut(&mut s.active_mut().unwrap().wb).names.push(gridcraft_model::DefinedName {
        name: "HiddenSentinel".into(),
        scope: None,
        formula: "$A$1".into(),
        comment: String::new(),
        hidden: true,
    });
    let before = s.doc().unwrap().wb.clone();
    let error =
        s.execute(TRANSFER, json!({"sheet":"Input","source":"A1","destinationSheet":"Output","at":"B1","operation":"move"})).unwrap_err().to_string();
    assert!(error.contains("caller-relative") && !error.contains("HiddenSentinel"));
    assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb));
}

#[test]
fn moves_preserve_unmoved_callers_of_local_relative_names() {
    let mut s = setup();
    for (cell, input) in [("B1", "9"), ("D3", "11"), ("E3", "22")] {
        s.execute("cell.set", json!({"cell":cell,"input":input})).unwrap();
    }
    s.execute("formulas.defineName", json!({"name":"Relative","scope":"Input","refersTo":"B1"})).unwrap();
    s.execute("cell.set", json!({"cell":"C3","input":"=Relative"})).unwrap();
    s.execute("home.insertSheet", json!({"name":"Output"})).unwrap();
    for target in ["Input", "Output"] {
        let before = s.doc().unwrap().wb.clone();
        let request = json!({"sheet":"Input","source":"B1","at":"C1","destinationSheet":target,"operation":"move"});
        assert!(s.execute(TRANSFER, request).unwrap_err().to_string().contains("caller-relative"));
        assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb));
        assert_eq!(get(&mut s, "Input", "C3")["value"], 11.0);
    }
}
#[test]
fn moved_name_bindings_and_untouched_callers_are_preserved_or_refused_before_editing() {
    for separate_destination_binding in [false, true] {
        let mut s = setup();
        s.execute("formulas.defineName", json!({"name":"Rate","scope":"Input","refersTo":"7"})).unwrap();
        s.execute("cell.set", json!({"cell":"A1","input":"=Rate"})).unwrap();
        s.execute("home.insertSheet", json!({"name":"Output"})).unwrap();
        if separate_destination_binding {
            s.execute("formulas.defineName", json!({"name":"Rate","scope":"Output","refersTo":"9"})).unwrap();
        }
        let before = s.doc().unwrap().wb.clone();
        let undo = s.doc().unwrap().undo.len();
        assert!(s.execute(TRANSFER, json!({"sheet":"Input","source":"A1","destinationSheet":"Output","at":"D1","operation":"move"})).is_err());
        assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb));
        assert_eq!(undo, s.doc().unwrap().undo.len());
        s.execute("formulas.defineName", json!({"name":"SafeRate","refersTo":"7"})).unwrap();
        s.execute("cell.set", json!({"sheet":"Input","cell":"A1","input":"=SafeRate"})).unwrap();
        s.execute("cell.set", json!({"sheet":"Input","cell":"B1","input":"=SafeRate"})).unwrap();
        s.execute(TRANSFER, json!({"sheet":"Input","source":"A1","destinationSheet":"Output","at":"D1","operation":"move"})).unwrap();
        assert_eq!(get(&mut s, "Output", "D1")["value"], 7.0);
        assert_eq!(get(&mut s, "Input", "B1")["value"], 7.0);
    }
}

#[test]
fn approved_overwrite_removes_destination_only_sidecars_even_under_blank_source_cells() {
    for operation in ["copy", "move", "transpose"] {
        let mut s = setup();
        let c = |s: &str| CellRef::parse(s).unwrap();
        let (second, third) = if operation == "transpose" { ("C2", "C3") } else { ("D1", "E1") };
        s.execute("review.newNote", json!({"cell":"A1","text":"source"})).unwrap();
        s.execute("review.newNote", json!({"cell":second,"text":"old"})).unwrap();
        let sh = std::sync::Arc::make_mut(&mut s.active_mut().unwrap().wb).sheet_mut(0).unwrap();
        sh.hyperlinks.insert(c(third), gridcraft_model::features::Hyperlink { target: "Input!A1".into(), tooltip: None, external: false });
        // The origin and target overlap at C1; everything read from the source must
        // use the original, even when the destination also has independent sidecars.
        let original = sh.hyperlinks.clone();
        let notes = sh.comments.clone();
        s.execute(TRANSFER, json!({"sheet":"Input","source":"A1:C1","at":"C1","operation":operation,"overwrite":true})).unwrap();
        let sh = &s.doc().unwrap().wb.sheets[0];
        assert_eq!(sh.comments[&c("C1")].text, "source");
        assert!(!sh.comments.contains_key(&c(second)));
        assert!(!sh.hyperlinks.contains_key(&c(third)));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.doc().unwrap().wb.sheets[0].comments, notes);
        assert_eq!(s.doc().unwrap().wb.sheets[0].hyperlinks, original);
    }
}

#[test]
fn cross_sheet_cut_retargets_formulas_and_preserves_user_clipboard_and_selection() {
    let mut s = setup();
    s.execute("range.setValues", json!({"range":"A1","values":[[7,"=A1*2","=B1"]]})).unwrap();
    s.execute("review.newComment", json!({"cell":"A1","text":"kept with the block"})).unwrap();
    s.execute("home.insertSheet", json!({"name":"Result"})).unwrap();
    s.execute("edit.cut", json!({"sheet":"Input","range":"C1"})).unwrap();
    let before = s.doc().unwrap().selection.clone();
    let out = s.execute(TRANSFER, json!({"sheet":"Input","source":"A1:B1","at":"F3","destinationSheet":"Result","operation":"move"})).unwrap();
    assert_eq!(out["destination"], "F3:G3");
    assert_eq!(s.doc().unwrap().selection, before);
    assert!(s.clipboard.as_ref().unwrap().cut);
    assert_eq!(s.clipboard.as_ref().unwrap().range.a1(), "C1");
    assert_eq!(get(&mut s, "Result", "G3")["value"], json!(14.0));
    assert!(get(&mut s, "Input", "C1")["formula"].as_str().unwrap().contains("G3"));
    let c = CellRef::parse("F3").unwrap();
    assert!(s.doc().unwrap().wb.sheets[1].comments.contains_key(&c));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(get(&mut s, "Input", "A1")["value"], json!(7.0));
    assert_eq!(get(&mut s, "Input", "C1")["formula"], "=B1");
    assert!(!s.doc().unwrap().wb.sheets[1].comments.contains_key(&c));
}

#[test]
fn column_transposition_preserves_gaps_and_refuses_occupied_tail_without_side_effects() {
    let mut s = setup();
    for (at, input) in [("A6", "north"), ("A8", "south"), ("D1", "existing"), ("Z999999", "unrelated")] {
        s.execute("cell.set", json!({"cell":at,"input":input})).unwrap();
    }
    let mut p = json!({"sheet":"Input","source":"A:A","at":"B1","operation":"transpose"});
    let before = s.doc().unwrap().wb.clone();
    assert!(s.execute(TRANSFER, p.clone()).is_err());
    assert!(std::sync::Arc::ptr_eq(&before, &s.doc().unwrap().wb));
    p["overwrite"] = true.into();
    let out = s.execute(TRANSFER, p).unwrap();
    assert_eq!((out["source"].as_str(), out["destination"].as_str()), (Some("A6:A8"), Some("B1:D1")));
    assert_eq!(get(&mut s, "Input", "D1")["value"], "south");
    assert!(get(&mut s, "Input", "C1")["value"].is_null());
    assert_eq!(get(&mut s, "Input", "A8")["value"], "south");
}

#[test]
fn reshaping_handles_quoted_delimiters_empty_fields_and_formula_looking_literals_in_one_step() {
    let mut s = setup();
    s.execute("cell.set", json!({"cell":"A2","input":"001,\"two,words\",,=B2"})).unwrap();
    s.execute("cell.set", json!({"cell":"A3","input":"\"multi\nline\",end"})).unwrap();
    let p = json!({"sheet":"Input","source":"A:A","at":"B2","delimiter":",","layout":"row"});
    let out = s.execute(RESHAPE, p).unwrap();
    assert_eq!(out["destination"], "B2:G2");
    for (a, v) in [("B2", "001"), ("C2", "two,words"), ("E2", "=B2"), ("F2", "multi\nline"), ("G2", "end")] {
        let cell = get(&mut s, "Input", a);
        assert_eq!(cell["value"], v);
        assert!(cell["formula"].is_null());
    }
    assert!(get(&mut s, "Input", "D2")["value"].is_null());
    s.execute("edit.undo", json!({})).unwrap();
    assert!(get(&mut s, "Input", "B2")["value"].is_null());
    assert!(get(&mut s, "Input", "G2")["value"].is_null());
}

#[test]
fn ragged_reshape_clears_padding_and_destination_metadata_with_one_undo() {
    for layout in ["rows", "columns"] {
        let mut s = setup();
        s.execute("range.setValues", json!({"range":"A1","values":[["p,q"],["r"]]})).unwrap();
        s.execute("cell.set", json!({"cell":"C2","input":"stale"})).unwrap();
        s.execute("review.newNote", json!({"cell":"C2","text":"old note"})).unwrap();
        s.execute("review.newNote", json!({"cell":"B1","text":"also old"})).unwrap();
        let params = json!({"sheet":"Input","source":"A1:A2","at":"B1","layout":layout,"delimiter":",","overwrite":true});
        let response = s.execute(RESHAPE, params).unwrap();
        assert_eq!(response["destination"], "B1:C2");
        let sh = &s.doc().unwrap().wb.sheets[0];
        let c = CellRef::parse("C2").unwrap();
        assert!(sh.value(c).is_empty());
        assert!(!sh.comments.contains_key(&c));
        assert!(!sh.comments.contains_key(&CellRef::parse("B1").unwrap()));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(get(&mut s, "Input", "C2")["value"], "stale");
        assert_eq!(s.doc().unwrap().wb.sheets[0].comments[&c].text, "old note");
    }
}
