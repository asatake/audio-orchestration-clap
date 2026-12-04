mod dsp;
mod hrtf;

fn main() -> nice_plug_xtask::Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some("hrtf") {
        args.next();
        return hrtf::run(hrtf::Args::parse(args)?);
    }
    nice_plug_xtask::main()
}
