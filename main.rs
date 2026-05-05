mod cli;
mod engine;
mod output;
mod stats;

use anyhow::Result;
use clap::Parser;
use colored::*;
use instant::Instant;

use cli::{Cli, Command};
use engine::{read_csv, read_parquet};
use output::{print_benchmark, print_schema, print_stats_table};

fn main() -> Result<()> {
    let cli = Cli::parse();

    print_banner();

    match cli.command {
        Command::Stats {
            file,
            columns,
            format,
            no_color,
        } => {
            if no_color {
                colored::control::set_override(false);
            }

            let start = Instant::now();
            let ext = file
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();

            println!(
                "  {} {}",
                "→ Reading".cyan().bold(),
                file.display().to_string().yellow()
            );

            let batches = match ext.as_str() {
                "parquet" => read_parquet(&file)?,
                "csv" => read_csv(&file)?,
                other => anyhow::bail!("Unsupported format: '{}'. Use .parquet or .csv", other),
            };

            let elapsed_read = start.elapsed();

            if batches.is_empty() {
                anyhow::bail!("File is empty or could not be read.");
            }

            let schema = batches[0].schema();
            let total_rows: usize = batches.iter().map(|b| b.num_rows()).sum();

            println!(
                "  {} {} rows across {} batches in {:.2}ms",
                "✓ Loaded".green().bold(),
                total_rows.to_string().white().bold(),
                batches.len().to_string().white(),
                elapsed_read.as_secs_f64() * 1000.0
            );

            // Filter columns if requested
            let target_columns: Vec<String> = if let Some(cols) = columns {
                cols.split(',').map(|s| s.trim().to_string()).collect()
            } else {
                schema.fields().iter().map(|f| f.name().clone()).collect()
            };

            let compute_start = Instant::now();
            let stats = stats::compute(&batches, &target_columns)?;
            let elapsed_compute = compute_start.elapsed();

            match format.as_deref() {
                Some("json") => {
                    println!("{}", serde_json::to_string_pretty(&stats)?);
                }
                _ => {
                    print_schema(&schema, total_rows);
                    print_stats_table(&stats);
                }
            }

            print_benchmark(elapsed_read, elapsed_compute, total_rows);
        }

        Command::Schema { file } => {
            let ext = file
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();

            let batches = match ext.as_str() {
                "parquet" => read_parquet(&file)?,
                "csv" => read_csv(&file)?,
                other => anyhow::bail!("Unsupported format: '{}'", other),
            };

            if batches.is_empty() {
                anyhow::bail!("Empty file");
            }

            let schema = batches[0].schema();
            let total_rows: usize = batches.iter().map(|b| b.num_rows()).sum();
            print_schema(&schema, total_rows);
        }

        Command::Bench { file, iterations } => {
            println!(
                "  {} Running {} iterations...\n",
                "⚡ Benchmark".yellow().bold(),
                iterations.to_string().white().bold()
            );

            let ext = file
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();

            let mut times: Vec<f64> = Vec::with_capacity(iterations);

            for i in 0..iterations {
                let t = Instant::now();
                let batches = match ext.as_str() {
                    "parquet" => read_parquet(&file)?,
                    "csv" => read_csv(&file)?,
                    _ => anyhow::bail!("Unsupported format"),
                };
                let rows: usize = batches.iter().map(|b| b.num_rows()).sum();
                let elapsed = t.elapsed().as_secs_f64() * 1000.0;
                times.push(elapsed);
                println!(
                    "    Run {:>2}: {:.2}ms  ({} rows)",
                    i + 1,
                    elapsed,
                    rows.to_string().dimmed()
                );
                let _ = rows; // prevent optimization
            }

            let avg = times.iter().sum::<f64>() / times.len() as f64;
            let min = times.iter().cloned().fold(f64::INFINITY, f64::min);
            let max = times.iter().cloned().fold(f64::NEG_INFINITY, f64::max);

            println!();
            println!("  {} avg={:.2}ms  min={:.2}ms  max={:.2}ms",
                "Summary".green().bold(), avg, min, max);
        }
    }

    Ok(())
}

fn print_banner() {
    println!(
        "\n  {} {}\n",
        "rdt".bright_cyan().bold(),
        "rust data tool — v0.1.0".dimmed()
    );
}
