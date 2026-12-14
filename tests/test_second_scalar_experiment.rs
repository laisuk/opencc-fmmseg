use opencc_fmmseg::{CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC};

#[test]
fn supplementary_prefix_long_key_and_dictionary_reload() {
    let key = format!("𠀀𠀁{}", "非常".repeat(35));
    let override_phrases = CustomDictSpec {
        slot: DictSlot::STPhrases,
        mode: CustomDictMode::Override,
        pairs: vec![
            ("𠀀".into(), "甲".into()),
            ("𠀀𠀁".into(), "乙".into()),
            (key.clone(), "丙".into()),
        ],
    };
    let append = CustomDictSpec {
        slot: DictSlot::STPhrases,
        mode: CustomDictMode::Append,
        pairs: vec![("𠀀𠀂".into(), "丁".into()), ("甲𠀀".into(), "戊".into())],
    };
    let specs = [override_phrases, append];
    let input = format!("{key}，𠀀𠀁，𠀀𠀂，甲𠀀，𠀀𠀃，𠀀");
    let expected = "丙，乙，丁，戊，甲𠀃，甲";
    let built = DictionaryMaxlength::from_zstd()
        .unwrap()
        .with_custom_dicts(&specs)
        .unwrap();
    let disk = tempfile::NamedTempFile::new().unwrap();
    built.serialize_to_cbor(disk.path()).unwrap();
    let loaded = DictionaryMaxlength::deserialize_from_cbor(disk.path()).unwrap();
    let text = DictionaryMaxlength::from_dicts_custom(&specs).unwrap();
    for dictionary in [built, loaded, text] {
        let mut converter = OpenCC::from_dictionary(dictionary);
        for parallel in [false, true] {
            converter.set_parallel(parallel);
            assert_eq!(converter.convert(&input, "s2t", false), expected);
            let repeated = format!("{input}\n").repeat(1000);
            assert_eq!(
                converter.convert(&repeated, "s2t", false),
                format!("{expected}\n").repeat(1000)
            );
        }
    }

    let text = DictionaryMaxlength::from_dicts_custom(&specs[..1]).unwrap();
    let reset = CustomDictSpec {
        slot: DictSlot::STPhrases,
        mode: CustomDictMode::Override,
        pairs: vec![],
    };
    let cleared = OpenCC::from_dictionary(text.with_custom_dicts(&[reset]).unwrap());
    assert_eq!(cleared.convert("𠀀𠀁", "s2t", false), "𠀀𠀁");
}
