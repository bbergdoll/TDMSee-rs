//! Times the open / window-read / full-index paths on a file:
//!
//!     cargo run --release -p tdmsee-core --example bench -- big.tdms

use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: bench <file.tdms>")?;
    let t = Instant::now();
    let mut reader = tdms::TdmsReader::open(&path, &mut |_| {})?;
    let file = reader.file_model();
    let ch = file.channels().next().ok_or("no channels")?.clone();
    println!(
        "open (head index): {:.3}s, {} channels, first channel {} values",
        t.elapsed().as_secs_f64(),
        file.channel_count(),
        ch.count_text()
    );

    let t = Instant::now();
    let w = reader.read_channel(ch.id, 0, 100_000, &mut |_| {})?;
    println!(
        "first 100k window: {:.4}s ({} values)",
        t.elapsed().as_secs_f64(),
        w.values.len()
    );

    let t = Instant::now();
    reader.advance_to_end(&mut |_| {})?;
    let file = reader.file_model();
    let ch = file.channel(ch.id).unwrap().clone();
    println!(
        "full index: {:.3}s, {} segments, exact count {}",
        t.elapsed().as_secs_f64(),
        reader.segment_count(),
        ch.count_text()
    );

    let start = ch.data_count.saturating_sub(150_000);
    let t = Instant::now();
    let w = reader.read_channel(ch.id, start, 100_000, &mut |_| {})?;
    println!(
        "100k window at {}: {:.4}s, first value {}",
        start,
        t.elapsed().as_secs_f64(),
        w.values.first().copied().unwrap_or(f64::NAN)
    );
    Ok(())
}
