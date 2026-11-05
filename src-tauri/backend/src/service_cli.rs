fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match clash_studio_backend::service::dispatch(&args) {
        Some(Ok(())) => (),
        Some(Err(error)) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
        None => {
            eprintln!("Development service: --native-backend --root PATH --data-dir PATH --port PORT --parent PID");
            std::process::exit(2);
        }
    }
}
