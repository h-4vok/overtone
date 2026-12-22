#[path = "../client.rs"]
mod client;
#[path = "../control.rs"]
mod control;
#[path = "../paths.rs"]
mod paths;
fn main() -> std::process::ExitCode {
    match control::run(&client::request) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
