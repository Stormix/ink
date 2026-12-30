use super::{Batch, Library, Reopen, covered, patch, update};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{ExportFormat, Node};
use ink_pen::figma::File;
use ink_scene::{ImageFormat, picture_on, resolve};
use serde_json::json;

#[test]
fn styled_words_and_export_sizes_survive_paste_edit_save_and_export() {
    let bytes = fig("a Bold😀Red", &[0, 0, 3, 3, 3, 3, 3, 3, 7, 7, 7]);
    let html = format!(
        "(figmeta){{}}(/figmeta)(figma){}(/figma)",
        STANDARD.encode(&bytes)
    );
    let (pasted, _) = File::from_html(&html)
        .unwrap()
        .unwrap()
        .layers("Paste")
        .unwrap();
    let (document, notes) = File::read(bytes).unwrap().import(&[0], "Import").unwrap();
    assert!(notes.iter().any(|note| note.contains("fixed width")));
    let check = |node: &Node| {
        let [bold, red] = node.typography.spans.as_slice() else {
            panic!("expected two styled runs: {:?}", node.typography.spans);
        };
        assert_eq!(covered(node, bold), "Bold😀");
        assert_eq!(bold.font_weight, Some(700));
        assert_eq!(covered(node, red), "Red");
        assert_eq!(red.color.as_deref(), Some("#FF0000"));
        let settings = &node.export_settings;
        assert_eq!(settings.len(), 2);
        assert!(settings.iter().all(|row| row.format == ExportFormat::Png));
        assert_eq!((settings[0].scale, settings[0].suffix.as_str()), (1., ""));
        assert_eq!(
            (settings[1].scale, settings[1].suffix.as_str()),
            (2., "@2x")
        );
    };
    check(&pasted.nodes[&pasted.roots[0]]);
    let id = document.roots[0].clone();
    check(&document.nodes[&id]);

    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let owner = library.create(document).unwrap();
    let edit = Batch {
        author: "human".into(),
        request_id: "edit".into(),
        base_revision: owner.revision(),
        label: "Edit".into(),
        commands: update(&id, patch(json!({ "text": "a new Bold😀Red" }))),
    };
    owner
        .apply_on(&owner.snapshot().document.pages[0].id, edit)
        .unwrap();
    let Reopen::Stored(place) = owner.close_for_restart().unwrap() else {
        panic!("the design was not kept");
    };
    drop(owner);
    let opened = library.open(&place).unwrap().snapshot();
    let node = &opened.document.nodes[&id];
    assert_eq!(node.text, "a new Bold😀Red");
    check(node);
    let scene = resolve(&opened.document);
    for row in &node.export_settings {
        let png = picture_on(&scene, &[&id], ImageFormat::Png, row.scale, None).unwrap();
        let image = image::load_from_memory(&png.bytes).unwrap().to_rgba8();
        assert_eq!(image.width(), (240. * row.scale) as u32);
        assert!(image.pixels().any(|p| p[0] > 200 && p[1] < 30 && p[3] > 0));
    }
}

#[test]
fn a_bad_style_id_does_not_split_an_emoji_or_drop_the_remaining_text() {
    let (doc, notes) = File::read(fig("😀?tail", &[3, 7, 42]))
        .unwrap()
        .import(&[0], "Import")
        .unwrap();
    let node = &doc.nodes[&doc.roots[0]];
    assert_eq!(node.text, "😀?tail");
    assert_eq!(node.typography.spans.len(), 1);
    assert_eq!(covered(node, &node.typography.spans[0]), "😀");
    assert!(notes.iter().any(|note| note.contains("missing styles")));
}

// Kiwi files carry their own schema. The reader needs the named component and variable
// fields even on a page that contains only text. All ids and counts here fit in one byte.
fn schema() -> Vec<u8> {
    let types = [
        (2, "Message nodeChanges:NodeChange[]"),
        (
            2,
            "NodeChange guid:GUID parentIndex:ParentIndex type:NodeType textData:TextData \
            fontName:FontName fillPaints:Paint[] styleID exportSettings:ExportSettings[] size:Vector \
            phase overrideKey symbolData componentPropAssignments componentPropDefs parameterConsumptionMap \
            derivedSymbolData guidPath overriddenSymbolID isSlotContent isStateGroup key version styleType isSoftDeleted",
        ),
        (
            2,
            "TextData characters:string characterStyleIDs:uint[] styleOverrideTable:NodeChange[]",
        ),
        (1, "GUID sessionID localID"),
        (1, "ParentIndex guid:GUID position:string"),
        (1, "FontName family:string style:string postscript:string"),
        (1, "Vector x:float y:float"),
        (1, "Color r:float g:float b:float a:float"),
        (2, "Paint type:PaintType color:Color"),
        (0, "PaintType SOLID"),
        (
            2,
            "ExportSettings suffix:string imageType:ImageType constraint:ExportConstraint",
        ),
        (0, "ImageType PNG"),
        (1, "ExportConstraint type:ExportConstraintType value:float"),
        (0, "ExportConstraintType CONTENT_SCALE CONTENT_WIDTH"),
        (2, "SymbolData symbolID symbolOverrides uniformScaleFactor"),
        (2, "GUIDPath guids"),
        (2, "ComponentPropAssignment defID value varValue"),
        (2, "ComponentPropValue boolValue textValue guidValue"),
        (2, "VariableData value dataType"),
        (
            2,
            "VariableAnyValue boolValue textValue textDataValue symbolIdValue slotContentIdValue propRefValue",
        ),
        (2, "SymbolId guid"),
        (2, "SlotContentId guid"),
        (2, "PropRefValue defId"),
        (
            2,
            "ComponentPropDef id initialValue parentPropDefId varValue",
        ),
        (2, "VariableDataMap entries"),
        (2, "VariableDataMapEntry variableData variableField"),
        (0, "VariableDataType PROP_REF"),
        (0, "NodePhase REMOVED"),
        (
            0,
            "NodeType CANVAS TEXT INSTANCE SYMBOL DOCUMENT VARIABLE VARIABLE_SET",
        ),
        (
            0,
            "VariableField OVERRIDDEN_SYMBOL_ID SLOT_CONTENT_ID VISIBLE TEXT_DATA",
        ),
    ];
    let mut out = vec![types.len() as u8];
    for (kind, definition) in types {
        let mut fields = definition.split_whitespace();
        out.extend(fields.next().unwrap().bytes());
        out.extend([0, kind, fields.clone().count() as u8]);
        for (index, field) in fields.enumerate() {
            let (name, ty) = field.split_once(':').unwrap_or((field, "uint"));
            let code = match ty.trim_end_matches("[]") {
                "uint" => 7,
                "float" => 9,
                "string" => 11,
                other => {
                    2 * types
                        .iter()
                        .position(|(_, def)| def.split_whitespace().next() == Some(other))
                        .unwrap() as u8
                }
            };
            out.extend(name.bytes());
            out.extend([0, code, u8::from(ty.ends_with("[]")), index as u8 + 1]);
        }
    }
    out
}

fn fig(text: &str, styles: &[u8]) -> Vec<u8> {
    let float = |value: f32| value.to_bits().rotate_left(9).to_le_bytes();
    let mut msg = vec![1, 2, 1, 0, 1, 3, 1, 0]; // nodeChanges, canvas 0:1
    msg.extend([1, 0, 2, 2, 0, 1, b'a', 0, 3, 2]); // text 0:2 on canvas 0:1
    msg.extend([9]);
    msg.extend(float(240.));
    msg.extend(float(48.));
    msg.extend(b"\x05sans-serif\0Regular\0\0");
    msg.extend([6, 1, 1, 1, 2, 0, 0, 0]); // black layer fill
    msg.extend(float(1.));
    msg.push(0);
    msg.extend([4, 1]);
    msg.extend(text.bytes());
    msg.extend([0, 2, styles.len() as u8]);
    msg.extend(styles);
    msg.extend([3, 2, 7, 3, 5]); // styleOverrideTable, style 3
    msg.extend(b"sans-serif\0Bold\0\0\0");
    msg.extend([7, 7, 6, 1, 1, 1, 2]); // style 7, one solid paint
    msg.extend(float(1.));
    msg.extend([0, 0]);
    msg.extend(float(1.));
    msg.extend([0, 0, 0]); // paint, style, textData
    msg.extend([8, 3]);
    for (suffix, constraint, scale) in [("", 1, 1.), ("-wide", 2, 64.), ("@2x", 1, 2.)] {
        msg.push(1);
        msg.extend(suffix.bytes());
        msg.extend([0, 2, 1, 3, constraint]);
        msg.extend(float(scale));
        msg.push(0);
    }
    msg.extend([0, 0]); // text, message
    let mut file = b"fig-kiwi".to_vec();
    file.extend(1u32.to_le_bytes());
    for bytes in [schema(), msg] {
        // One uncompressed DEFLATE block per chunk.
        let len = u16::try_from(bytes.len()).unwrap();
        file.extend((u32::from(len) + 5).to_le_bytes());
        file.push(1);
        file.extend(len.to_le_bytes());
        file.extend((!len).to_le_bytes());
        file.extend(bytes);
    }
    file
}
