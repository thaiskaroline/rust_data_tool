use anyhow::Result;
use arrow::record_batch::RecordBatch;
use std::fs::File;
use std::path::Path;

// ── Parquet reader ────────────────────────────────────────────────────────────

pub fn read_parquet(path: &Path) -> Result<Vec<RecordBatch>> {
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

    let file = File::open(path)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)?;

    // Use a large batch size to maximise throughput
    let reader = builder.with_batch_size(65_536).build()?;

    let batches: Result<Vec<_>, _> = reader.collect();
    Ok(batches?)
}

// ── CSV reader ────────────────────────────────────────────────────────────────

pub fn read_csv(path: &Path) -> Result<Vec<RecordBatch>> {
    use arrow::csv::ReaderBuilder;

    let file = File::open(path)?;

    // Infer schema from first 1 000 rows, then stream the rest
    let reader = ReaderBuilder::new(std::sync::Arc::new(infer_csv_schema(path)?))
        .with_header(true)
        .with_batch_size(65_536)
        .build(file)?;

    let batches: Result<Vec<_>, _> = reader.collect();
    Ok(batches?)
}

fn infer_csv_schema(path: &Path) -> Result<arrow_schema::Schema> {
    use arrow::csv::reader::Format;

    let file = File::open(path)?;
    let format = Format::default().with_header(true);
    let (schema, _) = format.infer_schema(file, Some(1_000))?;
    Ok(schema)
}
