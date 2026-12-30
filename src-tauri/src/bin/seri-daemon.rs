#[tokio::main]
async fn main() {
    if let Err(err) = seri_desk_lib::daemon::run_cli_from_env().await {
        eprintln!("seri-daemon error: {err}");
        std::process::exit(1);
    }
}
