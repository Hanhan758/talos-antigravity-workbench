mod assets;
mod metrics;
mod runtime;
mod services;
mod shutdown;
mod state;
mod transport;

fn main() -> std::process::ExitCode {
    match runtime::run(std::env::args_os().skip(1)) {
        Ok(code) => std::process::ExitCode::from(code),
        Err(error) => {
            eprintln!("TALOS Antigravity Workbench: {error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
