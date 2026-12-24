# cache-layer

A reusable cache layer for frequently accessed merchant and payment data.

## Features

- In-memory cache backend for development and local testing
- Optional Redis backend for production workflows
- TTL-based expiration and explicit invalidation
- Simple metrics for cache hits, misses, and evictions

## Usage

Add `cache-layer` as an internal workspace dependency and choose the desired feature flag:

- `default` / `memory`: in-memory cache implementation
- `redis-backend`: Redis-backed cache implementation

## Example

```rust
use cache_layer::{Cache, MemoryCache};

let cache = MemoryCache::new(1_000);
cache.set("merchant:123".to_string(), b"data".to_vec(), 3600).unwrap();
let cached = cache.get(&"merchant:123".to_string()).unwrap();
```

## Eviction policy

`MemoryCache` is bounded: the `max_entries` argument passed to `MemoryCache::new(max_entries)` sets the maximum number of entries the cache may hold at any time. When inserting a new entry would exceed this limit, the cache evicts the least-recently-used (LRU) entry to make room. Both `get` and `set` operations mark an entry as recently used, so entries that are accessed frequently are kept while entries that have not been touched for the longest time are evicted first.

Evictions are reported through the cache metrics: each evicted entry increments the `evictions` counter exposed via `CacheMetrics::evictions`. This allows callers to monitor cache pressure and tune `max_entries` accordingly.

Choose a `max_entries` value that reflects the expected working set of your workload; a value that is too small will cause frequent evictions and reduced hit rates, while a value that is too large will increase memory usage.