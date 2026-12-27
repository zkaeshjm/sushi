use std::path::PathBuf;
use std::process::Command;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: sushi <check|build|emit-ir|run> <file> [-o output]");
        std::process::exit(2);
    }
    let (command, rest) = if matches!(args[0].as_str(), "check" | "build" | "emit-ir" | "run") {
        (args[0].as_str(), &args[1..])
    } else {
        ("build", &args[..])
    };
    let mut input = None;
    let mut output = None;
    let mut index = 0;
    while index < rest.len() {
        if matches!(rest[index].as_str(), "-o" | "--output") {
            index += 1;
            if index >= rest.len() {
                eprintln!("missing output path after -o");
                std::process::exit(2);
            }
            output = Some(PathBuf::from(&rest[index]));
        } else if input.is_none() {
            input = Some(PathBuf::from(&rest[index]));
        }
        index += 1;
    }
    let Some(input) = input else {
        eprintln!("missing input file");
        std::process::exit(2);
    };
    match command {
        "check" => match sushi_driver::check_file(&input) {
            Ok(()) => {}
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        },
        "emit-ir" => match sushi_driver::emit_llvm_ir(&input) {
            Ok(ir) => print!("{ir}"),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        },
        "build" | "run" => {
            let output = output.unwrap_or_else(|| {
                input
                    .file_stem()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("sushi-program"))
            });
            match sushi_driver::build_file(&input, &output) {
                Ok(_) => {
                    if command == "run" {
                        match Command::new(&output).status() {
                            Ok(status) if status.success() => {}
                            Ok(status) => std::process::exit(status.code().unwrap_or(1)),
                            Err(error) => {
                                eprintln!("cannot run {}: {error}", output.display());
                                std::process::exit(1);
                            }
                        }
                    }
                }
                Err(message) => {
                    eprintln!("{message}");
                    std::process::exit(1);
                }
            }
        }
        _ => unreachable!(),
    }
}
