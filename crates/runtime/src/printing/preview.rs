//! Byte-budgeted (32 MiB) LRU preview cache with generation invalidation and prefetch helpers.
use crate::cache::ByteCache;
use crate::document::DocumentId;
use std::sync::Arc;

use super::budget::DEFAULT_PREVIEW_CACHE_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PreviewKey {
    pub document_id: DocumentId,
    pub document_revision: u64,
    pub plan_generation: u64,
    pub face_index: usize,
    pub max_side_px: u32,
}

#[derive(Clone, Debug)]
pub struct PreviewRaster {
    pub face_index: usize,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl PreviewRaster {
    pub fn byte_len(&self) -> usize {
        self.rgba.len()
    }
}

/// LRU byte-budgeted cache for rendered print-preview faces.
pub struct PreviewCache {
    cache: ByteCache<PreviewKey, PreviewRaster>,
    budget_bytes: usize,
}

impl Default for PreviewCache {
    fn default() -> Self {
        Self::new(DEFAULT_PREVIEW_CACHE_BYTES)
    }
}

impl PreviewCache {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            cache: ByteCache::new(budget_bytes),
            budget_bytes,
        }
    }

    pub fn get(&mut self, key: &PreviewKey) -> Option<Arc<PreviewRaster>> {
        self.cache.get(key)
    }

    pub fn insert(&mut self, key: PreviewKey, raster: PreviewRaster) -> Arc<PreviewRaster> {
        let size = raster.byte_len();
        let arc = Arc::new(raster);
        self.cache.insert(key, Arc::clone(&arc), size);
        arc
    }

    pub fn invalidate_document(&mut self, document_id: DocumentId) {
        self.cache.retain(|k| k.document_id != document_id);
    }

    pub fn invalidate_stale_generations(&mut self, keep_generation: u64) {
        self.cache.retain(|k| k.plan_generation == keep_generation);
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }

    pub fn bytes(&self) -> usize {
        self.cache.bytes()
    }

    pub fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }
}

/// Computes the visible sheet face plus bounded adjacent prefetch indices (at most 2 neighbors).
pub fn prioritized_preview_faces(current_face: usize, total_faces: usize) -> Vec<usize> {
    if total_faces == 0 || current_face >= total_faces {
        return Vec::new();
    }
    let mut order = Vec::with_capacity(3);
    order.push(current_face);
    if current_face + 1 < total_faces {
        order.push(current_face + 1);
    }
    if current_face > 0 {
        order.push(current_face - 1);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_cache_respects_budget_and_drops_stale_generations() {
        let mut cache = PreviewCache::new(1024);
        let k1 = PreviewKey {
            document_id: 1,
            document_revision: 0,
            plan_generation: 1,
            face_index: 0,
            max_side_px: 400,
        };
        let k2 = PreviewKey {
            plan_generation: 2,
            ..k1
        };
        cache.insert(
            k1,
            PreviewRaster {
                face_index: 0,
                width: 10,
                height: 10,
                rgba: vec![255; 400],
            },
        );
        cache.insert(
            k2,
            PreviewRaster {
                face_index: 0,
                width: 10,
                height: 10,
                rgba: vec![255; 400],
            },
        );
        assert_eq!(cache.bytes(), 800);
        cache.invalidate_stale_generations(2);
        assert!(cache.get(&k1).is_none());
        assert!(cache.get(&k2).is_some());
        assert_eq!(cache.bytes(), 400);
    }

    #[test]
    fn prioritized_faces_limits_prefetch_to_immediate_neighbors() {
        assert_eq!(prioritized_preview_faces(0, 10_000), vec![0, 1]);
        assert_eq!(prioritized_preview_faces(5, 10_000), vec![5, 6, 4]);
        assert_eq!(prioritized_preview_faces(9_999, 10_000), vec![9_999, 9_998]);
        assert!(prioritized_preview_faces(0, 0).is_empty());
    }
}
