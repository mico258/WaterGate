pub mod exact;
pub mod semantic;

pub fn read_or_miss<T>(layer: &'static str, result: anyhow::Result<Option<T>>) -> Option<T> {
    result.unwrap_or_else(|error| {
        tracing::warn!(%error, layer, "cache unavailable, treating as miss");
        None
    })
}

pub fn write_or_log(layer: &'static str, result: anyhow::Result<()>) {
    if let Err(error) = result {
        tracing::warn!(%error, layer, "cache write failed, continuing without caching");
    }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;

    #[test]
    fn read_failure_becomes_a_miss() {
        let result: anyhow::Result<Option<String>> = Err(anyhow!("redis is down"));

        assert_eq!(read_or_miss("l1", result), None);
    }

    #[test]
    fn read_hit_passes_through() {
        let result: anyhow::Result<Option<String>> = Ok(Some("cached".into()));

        assert_eq!(read_or_miss("l1", result).as_deref(), Some("cached"));
    }

    #[test]
    fn write_failure_does_not_panic() {
        write_or_log("l2", Err(anyhow!("qdrant is down")));
    }
}
