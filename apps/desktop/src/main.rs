mod adapters;
mod application;
mod bootstrap;
mod core;

fn main() -> std::process::ExitCode {
    bootstrap::run()
}

#[cfg(test)]
mod project_tests;
