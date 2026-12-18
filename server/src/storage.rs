use object_store::{aws::AmazonS3Builder, local::LocalFileSystem, ObjectStore};
use std::sync::Arc;

use crate::config::Config;

pub fn build(cfg: &Config) -> anyhow::Result<Arc<dyn ObjectStore>> {
    if cfg.storage == "s3" {
        // Accepts both the S3_* names and Railway bucket variable names.
        let get = |keys: &[&str]| keys.iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
        let bucket = get(&["S3_BUCKET", "BUCKET"]).ok_or_else(|| anyhow::anyhow!("S3_BUCKET is required"))?;
        let mut b = AmazonS3Builder::new().with_bucket_name(bucket);
        if let Some(v) = get(&["S3_ENDPOINT", "ENDPOINT", "AWS_ENDPOINT_URL"]) {
            b = b.with_allow_http(v.starts_with("http://")).with_endpoint(v);
        }
        b = b.with_region(get(&["S3_REGION", "REGION", "AWS_REGION"]).unwrap_or_else(|| "auto".into()));
        if let Some(v) = get(&["S3_ACCESS_KEY_ID", "ACCESS_KEY_ID", "AWS_ACCESS_KEY_ID"]) {
            b = b.with_access_key_id(v);
        }
        if let Some(v) = get(&["S3_SECRET_ACCESS_KEY", "SECRET_ACCESS_KEY", "AWS_SECRET_ACCESS_KEY"]) {
            b = b.with_secret_access_key(v);
        }
        let virtual_hosted = get(&["S3_VIRTUAL_HOSTED"]).as_deref() == Some("1");
        b = b.with_virtual_hosted_style_request(virtual_hosted);
        Ok(Arc::new(b.build()?))
    } else {
        std::fs::create_dir_all(&cfg.storage_dir)?;
        Ok(Arc::new(LocalFileSystem::new_with_prefix(&cfg.storage_dir)?))
    }
}
