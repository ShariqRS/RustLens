use clap::{Parser, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "rustlens",
    version,
    about = "A tiny cross-platform terminal system monitor"
)]
pub struct Cli {
    /// Refresh interval in milliseconds (200-10000)
    #[arg(
        short,
        long,
        default_value_t = 1000,
        value_parser = clap::value_parser!(u64).range(200..=10_000)
    )]
    pub refresh: u64,

    /// Colour theme
    #[arg(short, long, value_enum, default_value_t = ThemeName::Classic)]
    pub theme: ThemeName,

    /// Skip the splash screen
    #[arg(long)]
    pub no_splash: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ThemeName {
    Classic,
    Ocean,
    Mono,
}