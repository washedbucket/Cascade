//! Tests of core pieces: the KV ring, the byte cache, task priority, provider stores without secret values, mode
//! instructions and shared network rules.

use cascade_cli::engine::{Priority, cache::ByteLru, kv::KvRing, runtime::RuntimeQueue};

#[test]
fn kv_ring_is_bounded() {
    let mut ring = KvRing::new(2);
    ring.push(1);
    ring.push(2);
    ring.push(3);
    assert_eq!(ring.len(), 2);
    assert!(ring.is_full());
}

#[test]
fn cache_never_exceeds_capacity_when_evictable() {
    let mut c = ByteLru::new(10);
    c.insert("a", 7, false);
    let evicted = c.insert("b", 7, false);
    assert_eq!(c.used(), 7);
    assert_eq!(evicted.len(), 1);
}

#[test]
fn priority_order_is_interactive_first() {
    assert!(Priority::Interactive < Priority::Decode);
    assert!(Priority::Decode < Priority::Background);
    let mut q = RuntimeQueue::default();
    let low = q.submit(Priority::Maintenance);
    let high = q.submit(Priority::Interactive);
    assert_eq!(q.pop().map(|x| x.id), Some(high.id));
    assert_eq!(q.pop().map(|x| x.id), Some(low.id));
}

#[test]
fn cache_pinned_entries_survive_pressure() {
    let mut c = ByteLru::new(10);
    c.insert("hot", 8, true);
    let evicted = c.insert("cold", 8, false);
    assert_eq!(c.used(), 8);
    assert_eq!(evicted, vec!["cold"]);
}

#[test]
fn api_builtin_store_contains_remote_providers_without_secret_values() {
    let store = cascade_cli::api::builtin_store();
    let openai = store.providers.get("openai").unwrap();
    assert_eq!(openai.api_key_env.as_deref(), Some("OPENAI_API_KEY"));
    assert_eq!(openai.base_url, "https://api.openai.com/v1");
    let anthropic = store.providers.get("anthropic").unwrap();
    assert_eq!(anthropic.api_key_env.as_deref(), Some("ANTHROPIC_API_KEY"));
    assert_eq!(anthropic.base_url, "https://api.anthropic.com");
}

#[test]
fn api_provider_store_roundtrips_without_secret_values() {
    let dir = extras::tmp::tempdir().unwrap();
    let mut store = cascade_cli::api::builtin_store();
    store.active = Some("openai".into());
    cascade_cli::api::save(dir.path(), &store).unwrap();
    let loaded = cascade_cli::api::load(dir.path()).unwrap();
    assert_eq!(loaded.active.as_deref(), Some("openai"));
    assert_eq!(loaded.providers["openai"].api_key_env.as_deref(), Some("OPENAI_API_KEY"));
}

#[test]
fn mode_instructions_are_overridable_and_resettable() {
    let dir = extras::tmp::tempdir().unwrap();
    let default_text = cascade_cli::skills::effective_instructions(dir.path(), "code").unwrap();
    cascade_cli::skills::set_instructions(dir.path(), "code", "custom code policy".into()).unwrap();
    assert_eq!(cascade_cli::skills::effective_instructions(dir.path(), "code").unwrap(), "custom code policy");
    cascade_cli::skills::reset_instructions(dir.path(), "code").unwrap();
    assert_eq!(cascade_cli::skills::effective_instructions(dir.path(), "code").unwrap(), default_text);
}

#[test]
fn network_reuses_shared_policy_rules_for_subdomains() {
    let policy = cascade_cli::network::Policy {
        mode: cascade_cli::network::Mode::Allowlist,
        domains: vec!["example.com".into()],
        ..Default::default()
    };
    let url = url::Url::parse("https://api.example.com/v1").unwrap();
    assert!(cascade_cli::network::allowed(&policy, &url));
    let blocked = url::Url::parse("https://example.net/v1").unwrap();
    assert!(!cascade_cli::network::allowed(&policy, &blocked));
}

#[test]
fn unified_scheduler_prioritizes_decode_and_interactive_without_starvation() {
    let mut s = cascade_cli::engine::scheduler::UnifiedScheduler::new(8, 4, 4, 0.05);
    let low = s.submit(Priority::Maintenance, cascade_cli::engine::scheduler::Phase::Prefill, 4, 1);
    let high = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Decode, 0, 1);
    let first = s.schedule();
    assert_eq!(first.first().map(|x| x.0), Some(high));
    assert!(first.iter().any(|x| x.0 == high));
    let _ = low;
}

#[test]
fn paged_kv_reuses_released_blocks() {
    let mut pool = cascade_cli::engine::paged_kv::PagedKvPool::new(4, 4);
    assert_eq!(pool.reserve(1, 8).unwrap().len(), 2);
    assert_eq!(pool.free_blocks(), 2);
    assert_eq!(pool.release(1), 2);
    assert_eq!(pool.free_blocks(), 4);
    assert_eq!(pool.reserve(2, 12).unwrap().len(), 3);
    assert_eq!(pool.sequence_blocks(2), 3);
}

#[test]
fn prefix_cache_is_bounded() {
    let mut cache = cascade_cli::engine::prefix::PrefixCache::new(2, None);
    let a = cascade_cli::engine::prefix::PrefixKey::new(&[1, 2], "m", "chat");
    let b = cascade_cli::engine::prefix::PrefixKey::new(&[3, 4], "m", "chat");
    let c = cascade_cli::engine::prefix::PrefixKey::new(&[5, 6], "m", "chat");
    cache.insert(a, 2, 10);
    cache.insert(b, 2, 10);
    let _ = cache.get(a);
    cache.insert(c, 2, 10);
    assert_eq!(cache.len(), 2);
    assert!(cache.get(a).is_some());
}

#[test]
fn engine_plan_changes_for_interactive_and_server_modes() {
    use cascade_cli::engine::plan::{EngineMode, derive};
    let local = derive(100, 1000, 2000, 8192, 8, true, EngineMode::Local);
    let server = derive(100, 1000, 2000, 8192, 8, true, EngineMode::Server);
    assert!(server.tuning.max_batched_tokens >= local.tuning.max_batched_tokens);
    assert!(server.tuning.max_sequences >= local.tuning.max_sequences);
    assert!(!local.tuning.speculative);
}

#[test]
fn prefix_cache_reuses_block_aligned_prefix() {
    let mut cache = cascade_cli::engine::prefix::PrefixCache::new(8, None);
    for key in cascade_cli::engine::prefix::block_keys(&[1, 2, 3, 4, 5, 6, 7, 8], "m", "chat", 4) {
        cache.insert(key, 4, 10);
    }
    assert_eq!(cache.longest_cached_prefix(&[1, 2, 3, 4, 5, 6, 7, 8, 9], "m", "chat", 4), 8);
}

#[test]
fn scheduler_chunked_prefill_is_bounded() {
    let mut s = cascade_cli::engine::scheduler::UnifiedScheduler::new(6, 3, 2, 0.05);
    let id = s.submit(Priority::Prefill, cascade_cli::engine::scheduler::Phase::Prefill, 20, 1);
    let first = s.schedule();
    assert_eq!(first, vec![(id, cascade_cli::engine::scheduler::Phase::Prefill, 3)]);
}

#[test]
fn paged_kv_tracks_appended_tokens_without_growing_whole_cache() {
    let mut pool = cascade_cli::engine::paged_kv::PagedKvPool::new(4, 4);
    assert_eq!(pool.append_tokens(7, 5), Some(5));
    assert_eq!(pool.sequence_blocks(7), 2);
    assert_eq!(pool.release(7), 2);
    assert_eq!(pool.free_blocks(), 4);
}

#[test]
fn scheduler_transitions_prefill_to_decode() {
    let mut s = cascade_cli::engine::scheduler::UnifiedScheduler::new(8, 8, 4, 0.05);
    let id = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Prefill, 2, 3);
    let first = s.schedule();
    assert_eq!(first, vec![(id, cascade_cli::engine::scheduler::Phase::Prefill, 2)]);
    let second = s.schedule();
    assert_eq!(second, vec![(id, cascade_cli::engine::scheduler::Phase::Decode, 1)]);
}

#[test]
fn scheduler_does_not_run_one_request_twice_per_step() {
    let mut s = cascade_cli::engine::scheduler::UnifiedScheduler::new(8, 8, 4, 0.05);
    let first = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Prefill, 1, 3);
    let second = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Prefill, 1, 3);
    let scheduled = s.schedule();
    assert_eq!(scheduled.len(), 2);
    assert_ne!(scheduled[0].0, scheduled[1].0);
    assert!(scheduled.iter().any(|x| x.0 == first));
    assert!(scheduled.iter().any(|x| x.0 == second));
}

#[test]
fn domain_matcher_never_panics_on_non_ascii_input() {
    assert!(!cascade_cli::network::matches_domain("ä.example.com", "example.com"));
    assert!(cascade_cli::network::matches_domain("api.example.com", "example.com"));
    assert!(!cascade_cli::network::matches_domain("api.example.com", "ample.com"));
}

#[test]
fn scheduler_decode_beats_prefill_at_equal_priority() {
    let mut s = cascade_cli::engine::scheduler::UnifiedScheduler::new(8, 4, 4, 0.05);
    let prefill = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Prefill, 8, 2);
    let decode = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Decode, 0, 2);
    let first = s.schedule();
    assert_eq!(first.first().map(|x| x.0), Some(decode));
    assert!(first.iter().any(|x| x.0 == prefill));
}

#[test]
fn scheduler_preserves_older_arrival_for_equal_priority_and_phase() {
    let mut s = cascade_cli::engine::scheduler::UnifiedScheduler::new(1, 1, 1, 0.05);
    let older = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Decode, 0, 1);
    std::thread::sleep(std::time::Duration::from_millis(1));
    let newer = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Decode, 0, 1);
    assert_eq!(s.schedule().first().map(|x| x.0), Some(older));
    assert_eq!(s.schedule().first().map(|x| x.0), Some(newer));
}

#[test]
fn paged_kv_append_failure_does_not_partially_mutate_sequence() {
    let mut pool = cascade_cli::engine::paged_kv::PagedKvPool::new(1, 4);
    assert_eq!(pool.append_tokens(9, 4), Some(4));
    assert_eq!(pool.append_tokens(9, 1), None);
    assert_eq!(pool.sequence_blocks(9), 1);
    assert_eq!(pool.free_blocks(), 0);
}

#[test]
fn mapped_model_will_need_bounds_are_safe() {
    let dir = extras::tmp::tempdir().unwrap();
    let path = dir.path().join("model.bin");
    std::fs::write(&path, [0u8; 8192]).unwrap();
    let mapped = cascade_cli::engine::loader::map_read_only(&path).unwrap();
    mapped.will_need(0, 4096).unwrap();
    mapped.will_need(8192, 4096).unwrap();
}

#[test]
fn scheduler_schedule_into_reuses_caller_buffer() {
    let mut s = cascade_cli::engine::scheduler::UnifiedScheduler::new(4, 2, 2, 0.05);
    s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Decode, 0, 2);
    let mut out = Vec::with_capacity(2);
    s.schedule_into(&mut out);
    assert_eq!(out.len(), 1);
    s.schedule_into(&mut out);
    assert_eq!(out.len(), 1);
}

#[test]
fn scheduler_zero_new_tokens_does_not_schedule_decode() {
    let mut s = cascade_cli::engine::scheduler::UnifiedScheduler::new(4, 2, 2, 0.05);
    let id = s.submit(Priority::Interactive, cascade_cli::engine::scheduler::Phase::Decode, 0, 0);
    assert!(s.schedule().is_empty());
    assert_eq!(s.queue_len(), 0);
    let _ = id;
}
