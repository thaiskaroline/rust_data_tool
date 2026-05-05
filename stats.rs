use anyhow::Result;
use arrow::array::*;
use arrow::datatypes::DataType;
use arrow::record_batch::RecordBatch;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ColumnStats {
    pub name: String,
    pub dtype: String,
    pub count: usize,
    pub null_count: usize,
    pub null_pct: f64,

    // Numeric only
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub std_dev: Option<f64>,
    pub p25: Option<f64>,
    pub p50: Option<f64>,
    pub p75: Option<f64>,

    // String only
    pub unique_count: Option<usize>,
    pub min_len: Option<usize>,
    pub max_len: Option<usize>,
}

pub fn compute(batches: &[RecordBatch], target_columns: &[String]) -> Result<Vec<ColumnStats>> {
    if batches.is_empty() {
        return Ok(vec![]);
    }

    let schema = batches[0].schema();
    let mut results = Vec::new();

    for col_name in target_columns {
        let field = match schema.field_with_name(col_name) {
            Ok(f) => f,
            Err(_) => {
                eprintln!("Warning: column '{}' not found — skipping", col_name);
                continue;
            }
        };

        let col_idx = schema.index_of(col_name)?;

        // Collect all array chunks for this column across batches
        let arrays: Vec<&dyn Array> = batches
            .iter()
            .map(|b| b.column(col_idx).as_ref())
            .collect();

        let dtype_str = format!("{:?}", field.data_type());
        let total_rows: usize = arrays.iter().map(|a| a.len()).sum();
        let null_count: usize = arrays.iter().map(|a| a.null_count()).sum();
        let null_pct = if total_rows > 0 {
            null_count as f64 / total_rows as f64 * 100.0
        } else {
            0.0
        };

        let stats = match field.data_type() {
            DataType::Int8
            | DataType::Int16
            | DataType::Int32
            | DataType::Int64
            | DataType::UInt8
            | DataType::UInt16
            | DataType::UInt32
            | DataType::UInt64
            | DataType::Float32
            | DataType::Float64 => {
                let values = collect_numeric_values(&arrays, field.data_type());
                numeric_stats(col_name, &dtype_str, total_rows, null_count, null_pct, values)
            }

            DataType::Utf8 | DataType::LargeUtf8 => {
                string_stats(col_name, &dtype_str, total_rows, null_count, null_pct, &arrays)
            }

            _ => ColumnStats {
                name: col_name.clone(),
                dtype: dtype_str,
                count: total_rows,
                null_count,
                null_pct,
                min: None,
                max: None,
                mean: None,
                std_dev: None,
                p25: None,
                p50: None,
                p75: None,
                unique_count: None,
                min_len: None,
                max_len: None,
            },
        };

        results.push(stats);
    }

    Ok(results)
}

// ── Numeric helpers ───────────────────────────────────────────────────────────

fn collect_numeric_values(arrays: &[&dyn Array], dtype: &DataType) -> Vec<f64> {
    let mut values: Vec<f64> = Vec::new();

    for arr in arrays {
        match dtype {
            DataType::Int8 => push_cast::<Int8Array>(arr, &mut values),
            DataType::Int16 => push_cast::<Int16Array>(arr, &mut values),
            DataType::Int32 => push_cast::<Int32Array>(arr, &mut values),
            DataType::Int64 => push_cast::<Int64Array>(arr, &mut values),
            DataType::UInt8 => push_cast::<UInt8Array>(arr, &mut values),
            DataType::UInt16 => push_cast::<UInt16Array>(arr, &mut values),
            DataType::UInt32 => push_cast::<UInt32Array>(arr, &mut values),
            DataType::UInt64 => push_cast::<UInt64Array>(arr, &mut values),
            DataType::Float32 => push_cast::<Float32Array>(arr, &mut values),
            DataType::Float64 => push_cast::<Float64Array>(arr, &mut values),
            _ => {}
        }
    }
    values
}

fn push_cast<A>(arr: &dyn Array, out: &mut Vec<f64>)
where
    A: 'static + Array,
    for<'a> &'a A: IntoIterator<Item = Option<<A as arrow::array::Array>::Item>>,
    <A as arrow::array::Array>::Item: Into<f64> + Copy,
{
    if let Some(typed) = arr.as_any().downcast_ref::<A>() {
        for v in typed.iter().flatten() {
            out.push(v.into());
        }
    }
}

fn numeric_stats(
    name: &str,
    dtype: &str,
    count: usize,
    null_count: usize,
    null_pct: f64,
    mut values: Vec<f64>,
) -> ColumnStats {
    if values.is_empty() {
        return ColumnStats {
            name: name.to_string(),
            dtype: dtype.to_string(),
            count,
            null_count,
            null_pct,
            min: None,
            max: None,
            mean: None,
            std_dev: None,
            p25: None,
            p50: None,
            p75: None,
            unique_count: None,
            min_len: None,
            max_len: None,
        };
    }

    let n = values.len() as f64;
    let sum: f64 = values.iter().sum();
    let mean = sum / n;

    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    let std_dev = variance.sqrt();

    values.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let min = values[0];
    let max = *values.last().unwrap();
    let p25 = percentile(&values, 25.0);
    let p50 = percentile(&values, 50.0);
    let p75 = percentile(&values, 75.0);

    ColumnStats {
        name: name.to_string(),
        dtype: dtype.to_string(),
        count,
        null_count,
        null_pct,
        min: Some(min),
        max: Some(max),
        mean: Some(mean),
        std_dev: Some(std_dev),
        p25: Some(p25),
        p50: Some(p50),
        p75: Some(p75),
        unique_count: None,
        min_len: None,
        max_len: None,
    }
}

fn percentile(sorted: &[f64], pct: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    let idx = (pct / 100.0 * (n - 1) as f64) as usize;
    sorted[idx.min(n - 1)]
}

// ── String helpers ────────────────────────────────────────────────────────────

fn string_stats(
    name: &str,
    dtype: &str,
    count: usize,
    null_count: usize,
    null_pct: f64,
    arrays: &[&dyn Array],
) -> ColumnStats {
    use std::collections::HashSet;
    let mut unique: HashSet<String> = HashSet::new();
    let mut min_len = usize::MAX;
    let mut max_len = 0usize;

    for arr in arrays {
        if let Some(sa) = arr.as_any().downcast_ref::<StringArray>() {
            for v in sa.iter().flatten() {
                let l = v.len();
                if l < min_len {
                    min_len = l;
                }
                if l > max_len {
                    max_len = l;
                }
                unique.insert(v.to_string());
            }
        } else if let Some(sa) = arr.as_any().downcast_ref::<LargeStringArray>() {
            for v in sa.iter().flatten() {
                let l = v.len();
                if l < min_len {
                    min_len = l;
                }
                if l > max_len {
                    max_len = l;
                }
                unique.insert(v.to_string());
            }
        }
    }

    ColumnStats {
        name: name.to_string(),
        dtype: dtype.to_string(),
        count,
        null_count,
        null_pct,
        min: None,
        max: None,
        mean: None,
        std_dev: None,
        p25: None,
        p50: None,
        p75: None,
        unique_count: Some(unique.len()),
        min_len: if min_len == usize::MAX { None } else { Some(min_len) },
        max_len: Some(max_len),
    }
}
