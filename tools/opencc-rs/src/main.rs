mod office_converter;
mod text_converter;

use clap::{
    builder::{StringValueParser, TypedValueParser, ValueParser},
    Arg, ArgMatches, Command,
};
use encoding_rs::Encoding;
use office_converter::OfficeConverter;
use opencc_fmmseg::{DetofuLevel, DetofuMap, DictionaryMaxlength, OpenCC, OpenccConfig};
use opencc_tool_common::{parse_custom_dict_spec, read_convert_input};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::OnceLock;
use text_converter::{
    create_text_converter, NormalizationMode, TextConverter, TextConverterOptions,
};

const OFFICE_FORMATS: &[&str] = &["docx", "xlsx", "pptx", "odt", "ods", "odp", "epub"];

fn main() {
    let matches = build_cli().get_matches();

    let result = match matches.subcommand() {
        Some(("convert", sub)) => handle_convert(sub),
        Some(("office", sub)) => handle_office(sub),
        _ => unreachable!(),
    };

    if let Err(error) = result {
        eprintln!("❌  Error: {error}");
        std::process::exit(1);
    }
}

fn build_cli() -> Command {
    Command::new("opencc-rs")
        .about("OpenCC Rust: Command Line Open Chinese Converter")
        .version(env!("OPENCC_CLI_VERSION"))
        .disable_version_flag(true)
        .arg(
            Arg::new("version")
                .short('v')
                .long("version")
                .action(clap::ArgAction::Version)
                .help("Print version information"),
        )
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("convert")
                .about("Convert plain text using OpenCC")
                .args(common_args())
                .arg(
                    Arg::new("keep-ids")
                        .long("keep-ids")
                        .help("Preserve Unicode IDS expressions during conversion")
                        .action(clap::ArgAction::SetTrue),
                )
                .arg(
                    Arg::new("quiet")
                        .short('q')
                        .long("quiet")
                        .action(clap::ArgAction::SetTrue)
                        .help("Suppress input encoding detection messages"),
                )
                .arg(
                    Arg::new("in_enc")
                        .long("in-enc")
                        .value_name("encoding")
                        .help("Input encoding (default: auto for files, UTF-8 for stdin)"),
                )
                .arg(
                    Arg::new("out_enc")
                        .long("out-enc")
                        .value_name("encoding")
                        .default_value("UTF-8")
                        .help(
                            "Output encoding: UTF-8, UTF-16LE (Unicode), UTF-16BE, \
                             GB18030, GBK, GB2312, Big5, Shift-JIS, etc. \
                             (UTF-16 output includes BOM)",
                        ),
                ),
        )
        .subcommand(
            Command::new("office")
                .about("Convert Office or EPUB documents using OpenCC")
                .args(common_args())
                .arg(
                    Arg::new("format")
                        .short('f')
                        .long("format")
                        .value_name("ext")
                        .help("Force document format: docx, odt, epub..."),
                )
                .arg(
                    Arg::new("keep_font")
                        .short('k')
                        .long("keep-font")
                        .action(clap::ArgAction::SetTrue)
                        .help("Preserve original font styles"),
                )
                .arg(
                    Arg::new("convert_filename")
                        .short('F')
                        .long("convert-filename")
                        .action(clap::ArgAction::SetTrue)
                        .help(
                            "Convert the output filename using the selected OpenCC configuration",
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn convert_file_preserves_original_line_endings() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir();
        let input_path = temp_dir.join(format!("opencc-rs-newline-{nonce}.in.txt"));
        let output_path = temp_dir.join(format!("opencc-rs-newline-{nonce}.out.txt"));

        fs::write(&input_path, "汉字\r\n转换\n测试\r完成").unwrap();

        let matches = build_cli()
            .try_get_matches_from([
                "opencc-rs",
                "convert",
                "-i",
                input_path.to_str().unwrap(),
                "-o",
                output_path.to_str().unwrap(),
                "-c",
                "s2t",
            ])
            .unwrap();
        let (_, convert_matches) = matches.subcommand().unwrap();

        handle_convert(convert_matches).unwrap();

        let output = fs::read_to_string(&output_path).unwrap();
        assert_eq!(output, "漢字\r\n轉換\n測試\r完成");

        let _ = fs::remove_file(input_path);
        let _ = fs::remove_file(output_path);
    }

    #[test]
    fn utf16_output_writes_bom_and_surrogate_pairs() {
        for (label, expected) in [
            ("UTF-16LE", [0xff, 0xfe, 0x41, 0x00, 0x40, 0xd8, 0x00, 0xdc]),
            ("Unicode", [0xff, 0xfe, 0x41, 0x00, 0x40, 0xd8, 0x00, 0xdc]),
            ("cp1200", [0xff, 0xfe, 0x41, 0x00, 0x40, 0xd8, 0x00, 0xdc]),
            ("UTF-16BE", [0xfe, 0xff, 0x00, 0x41, 0xd8, 0x40, 0xdc, 0x00]),
            (
                "UnicodeFFFE",
                [0xfe, 0xff, 0x00, 0x41, 0xd8, 0x40, 0xdc, 0x00],
            ),
            ("cp1201", [0xfe, 0xff, 0x00, 0x41, 0xd8, 0x40, 0xdc, 0x00]),
        ] {
            validate_output_encoding(label).unwrap();
            let mut output = Vec::new();
            encode_and_write_output("A𠀀", label, &mut output).unwrap();
            assert_eq!(output, expected, "{label}");
        }
    }

    #[test]
    fn validation_rejects_invalid_encoding_and_output_paths() {
        assert_eq!(
            validate_output_encoding("definitely-not-an-encoding")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            validate_output_path("").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            validate_output_path(std::env::temp_dir())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn validation_rejects_same_input_and_output() {
        let path = Path::new("same.txt");
        assert_eq!(
            validate_distinct_input_output(path, path)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn detofu_file_requires_existing_regular_file() {
        let matches = build_cli()
            .try_get_matches_from([
                "opencc-rs",
                "convert",
                "-c",
                "t2s",
                "--detofu",
                "all",
                "--detofu-file",
                "definitely-missing-tofu-file.txt",
            ])
            .unwrap();

        let (_, sub) = matches.subcommand().unwrap();
        let err = build_detofu_map(sub).unwrap_err();

        assert!(err.to_string().contains("Input file not found:"));
    }

    #[test]
    fn detofu_file_loads_custom_mapping() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir();
        let my_dict_path = temp_dir.join(format!("opencc-rs-detofu-{nonce}.dict.txt"));

        // Deliberately differs from the built-in mapping.
        fs::write(&my_dict_path, "𧜗\t測\tB\n").unwrap();

        let matches = build_cli()
            .try_get_matches_from([
                "opencc-rs",
                "convert",
                "-c",
                "s2t",
                "--detofu",
                "all",
                "--detofu-file",
                my_dict_path.to_str().unwrap(),
            ])
            .unwrap();

        let (_, sub) = matches.subcommand().unwrap();
        let map = build_detofu_map(sub).unwrap().unwrap();

        assert_eq!(map.detofu("𧜗"), "測");

        let _ = fs::remove_file(my_dict_path);
    }

    #[test]
    fn text_converter_applies_normalize_convert_detofu_pipeline() {
        let cc = OpenCC::new();
        let map = DetofuMap::builtin(DetofuLevel::ExtB);

        let converter = create_text_converter(
            &cc,
            TextConverterOptions {
                config: "t2s",
                punctuation: false,
                normalization: NormalizationMode::CompatExtended,
                detofu_map: Some(&map),
            },
        );

        assert_eq!(converter.convert("聼𧜗"), "听䘞");
    }
}

fn get_supported_configs() -> &'static str {
    static SUPPORTED: OnceLock<String> = OnceLock::new();
    SUPPORTED.get_or_init(|| {
        let mut s = String::with_capacity(128);
        for (i, cfg) in OpenccConfig::ALL.iter().enumerate() {
            if i > 0 {
                s.push_str(" | ");
            }
            s.push_str(cfg.as_str());
        }
        s
    })
}

fn config_value_parser() -> ValueParser {
    ValueParser::new(StringValueParser::new().try_map(|s| {
        OpenccConfig::try_from(s.as_str())
            .map(OpenccConfig::as_str)
            .map(str::to_owned)
            .map_err(|_| format!("\nSupported configs: {}", get_supported_configs()))
    }))
}

fn common_args() -> Vec<Arg> {
    vec![
        Arg::new("input")
            .short('i')
            .long("input")
            .value_name("file")
            .help("Input file (use stdin if omitted for non-office documents)"),
        Arg::new("output")
            .short('o')
            .long("output")
            .value_name("file")
            .help("Output file (use stdout if omitted for non-office documents)"),
        Arg::new("config")
            .short('c')
            .long("config")
            .required(true)
            .value_parser(config_value_parser())
            .help(format!(
                "Conversion configuration ({})",
                get_supported_configs()
            )),
        Arg::new("punct")
            .short('p')
            .long("punct")
            .action(clap::ArgAction::SetTrue)
            .help("Enable punctuation conversion"),
        Arg::new("norm-compat")
            .short('n')
            .long("norm-compat")
            .action(clap::ArgAction::SetTrue)
            .help("Normalize CJK Compatibility Ideographs before conversion."),
        Arg::new("norm-compat-extended")
            .short('E')
            .long("norm-compat-extended")
            .action(clap::ArgAction::SetTrue)
            .help("Normalize extended Unicode compatibility forms before conversion."),
        Arg::new("detofu")
            .long("detofu")
            .value_name("LEVEL")
            .num_args(0..=1)
            .default_missing_value("all")
            .help("Apply tofu-safe fallback after conversion: all, ext-b, ext-c, ext-d, ext-e, ext-f, ext-g, ext-h, ext-i"),
        Arg::new("detofu-file")
            .long("detofu-file")
            .value_name("FILE")
            .requires("detofu")
            .help(
                "Load additional DeTofu fallback mappings from a UTF-8 text file. \
         Custom mappings override built-in mappings (requires --detofu)",
            ),
        Arg::new("custom-dict")
            .short('D')
            .long("custom-dict")
            .value_name("SLOT:MODE:FILE")
            .action(clap::ArgAction::Append)
            .help("Custom dictionary file, e.g. HKPhrasesRev:append:my_hk_dict.txt (slot names are ASCII case-insensitive)"),
    ]
}

fn handle_convert(matches: &ArgMatches) -> Result<(), Box<dyn std::error::Error>> {
    let input_file = matches.get_one::<String>("input");
    let output_file = matches.get_one::<String>("output");
    let config = matches.get_one::<String>("config").unwrap();
    let in_enc = matches.get_one::<String>("in_enc").map(String::as_str);
    let out_enc = matches.get_one::<String>("out_enc").unwrap();
    let punctuation = matches.get_flag("punct");

    validate_output_encoding(out_enc)?;
    if let Some(input) = input_file {
        validate_input_file(input)?;
    }
    if let Some(path) = output_file {
        validate_output_path(path)?;
        if let Some(input) = input_file {
            validate_distinct_input_output(input, path)?;
        }
    }

    let detofu_map = build_detofu_map(matches)?;
    let mut cc = build_opencc(matches)?;

    if matches.get_flag("keep-ids") {
        cc.set_preserve_ids(true);
    }

    let text_converter = create_text_converter(
        &cc,
        TextConverterOptions {
            config,
            punctuation,
            normalization: normalization_mode(matches),
            detofu_map: detofu_map.as_ref(),
        },
    );

    let input_str = read_convert_input(
        input_file.map(String::as_str),
        in_enc,
        matches.get_flag("quiet"),
        "Input text to convert, <ctrl-z/d> to submit:",
    )?;
    let output_str = text_converter.convert(&input_str);

    let is_console_output = output_file.is_none();
    let mut output: Box<dyn Write> = match output_file {
        Some(file_name) => Box::new(BufWriter::new(File::create(file_name)?)),
        None => Box::new(BufWriter::new(io::stdout().lock())),
    };

    let final_output = if is_console_output && !output_str.ends_with('\n') {
        format!("{output_str}\n")
    } else {
        output_str
    };

    encode_and_write_output(&final_output, out_enc, &mut output)?;
    output.flush()?;

    Ok(())
}

fn handle_office(matches: &ArgMatches) -> Result<(), Box<dyn std::error::Error>> {
    let input_file = matches
        .get_one::<String>("input")
        .ok_or("Input file is required for office mode")?;
    let output_file = matches.get_one::<String>("output");
    let config = matches.get_one::<String>("config").unwrap();
    let punctuation = matches.get_flag("punct");
    let keep_font = matches.get_flag("keep_font");
    let convert_filename = matches.get_flag("convert_filename");
    let format = matches.get_one::<String>("format").map(String::as_str);

    validate_input_file(input_file)?;
    if let Some(path) = output_file {
        validate_output_path(path)?;
    }

    let cc = build_opencc(matches)?;
    let detofu_map = build_detofu_map(matches)?;
    let text_converter = create_text_converter(
        &cc,
        TextConverterOptions {
            config,
            punctuation,
            normalization: normalization_mode(matches),
            detofu_map: detofu_map.as_ref(),
        },
    );

    let office_format = resolve_office_format(input_file, format)?;
    let final_output = resolve_office_output(
        input_file,
        output_file,
        &office_format,
        convert_filename,
        &text_converter,
    );

    validate_output_path(&final_output)?;
    validate_distinct_input_output(input_file, &final_output)?;

    let result = OfficeConverter::convert(
        input_file,
        &final_output,
        &office_format,
        keep_font,
        &text_converter,
    )?;

    if !result.success {
        return Err(format!("Office document conversion failed: {}", result.message).into());
    }

    eprintln!("{}\n📁  Output saved to: {}", result.message, final_output);
    Ok(())
}

fn normalization_mode(matches: &ArgMatches) -> NormalizationMode {
    if matches.get_flag("norm-compat-extended") {
        NormalizationMode::CompatExtended
    } else if matches.get_flag("norm-compat") {
        NormalizationMode::Compat
    } else {
        NormalizationMode::None
    }
}

fn resolve_office_format(
    input_file: &str,
    format: Option<&str>,
) -> Result<String, Box<dyn std::error::Error>> {
    let format = match format {
        Some(format) => format.trim().to_ascii_lowercase(),
        None => Path::new(input_file)
            .extension()
            .and_then(|extension| extension.to_str())
            .ok_or("Cannot infer file extension. Please provide --format.")?
            .to_ascii_lowercase(),
    };

    if OFFICE_FORMATS.contains(&format.as_str()) {
        Ok(format)
    } else {
        Err(format!(
            "Unsupported Office/EPUB format: {format}. Supported formats: {}",
            OFFICE_FORMATS.join(", ")
        )
        .into())
    }
}

fn resolve_office_output<F>(
    input_file: &str,
    output_file: Option<&String>,
    office_format: &str,
    convert_filename: bool,
    text_converter: &TextConverter<F>,
) -> String
where
    F: Fn(&str) -> String,
{
    if let Some(path) = output_file {
        return if Path::new(path).extension().is_none() {
            format!("{path}.{office_format}")
        } else {
            path.clone()
        };
    }

    let input_path = Path::new(input_file);
    let parent = input_path.parent().unwrap_or_else(|| Path::new("."));

    let file_stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");

    let file_stem = if convert_filename {
        text_converter.convert(file_stem)
    } else {
        file_stem.to_owned()
    };

    parent
        .join(format!("{file_stem}_converted.{office_format}"))
        .to_string_lossy()
        .into_owned()
}

fn build_opencc(matches: &ArgMatches) -> Result<OpenCC, Box<dyn std::error::Error>> {
    let Some(values) = matches.get_many::<String>("custom-dict") else {
        return Ok(OpenCC::new());
    };

    let specs = values
        .map(|v| parse_custom_dict_spec(v))
        .collect::<Result<Vec<_>, _>>()?;

    for spec in &specs {
        for file in &spec.files {
            validate_input_file(file)?;
        }
    }

    let dictionary = DictionaryMaxlength::from_zstd()?.with_custom_dict_files(&specs)?;

    Ok(OpenCC::from_dictionary(dictionary))
}

fn encode_and_write_output(output_str: &str, enc: &str, output: &mut dyn Write) -> io::Result<()> {
    // Native UTF-16 encoding with BOM.
    if let Some(big_endian) = resolve_utf16_endian(enc) {
        let encoded = encode_utf16_bytes(output_str, big_endian, true);
        return output.write_all(&encoded);
    }

    let encoding = Encoding::for_label(enc.as_bytes()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Unsupported output encoding: {enc}"),
        )
    })?;

    // Zero-transcoding UTF-8 fast path, including recognized aliases.
    if encoding == encoding_rs::UTF_8 {
        return output.write_all(output_str.as_bytes());
    }

    let (encoded, _, had_errors) = encoding.encode(output_str);

    if had_errors {
        eprintln!(
            "Warning: Some characters could not be represented in {enc}; \
             HTML numeric character references were emitted."
        );
    }

    output.write_all(&encoded)
}

fn encode_utf16_bytes(text: &str, big_endian: bool, with_bom: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len().saturating_add(2));

    if with_bom {
        bytes.extend_from_slice(if big_endian {
            &[0xFE, 0xFF]
        } else {
            &[0xFF, 0xFE]
        });
    }

    for unit in text.encode_utf16() {
        let encoded = if big_endian {
            unit.to_be_bytes()
        } else {
            unit.to_le_bytes()
        };

        bytes.extend_from_slice(&encoded);
    }

    bytes
}

/// Returns the byte order for a recognized UTF-16 encoding label.
/// Some(false) = little-endian, Some(true) = big-endian.
fn resolve_utf16_endian(enc: &str) -> Option<bool> {
    let label = enc.trim().to_ascii_lowercase().replace(['-', '_'], "");

    match label.as_str() {
        "utf16" | "utf16le" | "unicode" | "cp1200" | "1200" => Some(false),
        "utf16be" | "unicodefffe" | "cp1201" | "1201" => Some(true),
        _ if Encoding::for_label(enc.as_bytes()) == Some(encoding_rs::UTF_16LE) => Some(false),
        _ if Encoding::for_label(enc.as_bytes()) == Some(encoding_rs::UTF_16BE) => Some(true),
        _ => None,
    }
}

fn validate_output_encoding(enc: &str) -> io::Result<()> {
    if resolve_utf16_endian(enc).is_some() || Encoding::for_label(enc.as_bytes()).is_some() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Unsupported encoding: {enc}"),
        ))
    }
}

fn validate_output_path<P: AsRef<Path>>(path: P) -> io::Result<()> {
    let path = path.as_ref();

    if path.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Output path cannot be empty",
        ));
    }

    if path.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Output path is a directory: {}", path.display()),
        ));
    }

    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        let metadata = std::fs::metadata(parent).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "Cannot access output directory {}: {error}",
                    parent.display()
                ),
            )
        })?;
        if !metadata.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Output parent is not a directory: {}", parent.display()),
            ));
        }
    }

    Ok(())
}

fn validate_distinct_input_output<I: AsRef<Path>, O: AsRef<Path>>(
    input: I,
    output: O,
) -> io::Result<()> {
    let input_path = input.as_ref();
    let output_path = output.as_ref();

    if input_path == output_path {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Input and output refer to the same file: {}",
                output_path.display()
            ),
        ));
    }

    if output_path.exists() {
        if let (Ok(input), Ok(output)) = (
            std::fs::canonicalize(input_path),
            std::fs::canonicalize(output_path),
        ) {
            if output == input {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "Input and output refer to the same file: {}",
                        output_path.display()
                    ),
                ));
            }
        }
    }

    Ok(())
}

fn validate_input_file<P: AsRef<Path>>(path: P) -> io::Result<()> {
    let path = path.as_ref();

    let metadata = std::fs::metadata(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("Input file not found: {}", path.display()),
            )
        } else {
            io::Error::new(
                error.kind(),
                format!("Cannot access input file {}: {error}", path.display()),
            )
        }
    })?;

    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Input path is not a file: {}", path.display()),
        ));
    }

    Ok(())
}

fn build_detofu_map(matches: &ArgMatches) -> Result<Option<DetofuMap>, Box<dyn std::error::Error>> {
    let Some(level) = matches.get_one::<String>("detofu") else {
        return Ok(None);
    };

    let level = DetofuLevel::parse(level)?;
    let map = DetofuMap::builtin(level);

    match matches.get_one::<String>("detofu-file") {
        Some(path) => {
            validate_input_file(path)?;
            Ok(Some(map.with_custom_file(path)?))
        }
        None => Ok(Some(map)),
    }
}
