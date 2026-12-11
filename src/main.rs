fn main() {
    std::process::exit(awsr::driver::run_os(std::env::args_os().skip(1)));
}
