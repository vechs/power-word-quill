-- Run in a fresh psql connection. Report aggregate pressure only. Do not
-- collect statement texts, parameters, client addresses or account names.
BEGIN READ ONLY;
SET LOCAL statement_timeout='5s';
SET LOCAL lock_timeout='500ms';
SET LOCAL search_path=pg_catalog;
SELECT pg_is_in_recovery() AS standby,
       current_setting('max_connections')::int AS cluster_capacity,
       count(*) FILTER (WHERE backend_type='client backend') AS connected_clients,
       count(*) FILTER (WHERE datname=current_database() AND wait_event_type='Lock') AS waiting,
       max(now()-xact_start) FILTER (WHERE datname=current_database() AND pid<>pg_backend_pid()) AS oldest_tx
FROM pg_stat_activity;
SELECT count(*) AS invalid_indexes FROM pg_index i
 JOIN pg_class t ON t.oid=i.indrelid
 WHERE t.relnamespace='public'::regnamespace AND NOT i.indisvalid;
SELECT relname, n_live_tup, n_dead_tup, n_mod_since_analyze, last_autovacuum, last_autoanalyze
FROM pg_stat_user_tables WHERE schemaname='public'
ORDER BY n_dead_tup DESC, relname LIMIT 20;
SELECT wal_bytes,wal_records,wal_fpi,stats_reset FROM pg_stat_wal;
WITH head AS (
 SELECT CASE WHEN pg_is_in_recovery() THEN pg_last_wal_replay_lsn()
             ELSE pg_current_wal_lsn() END AS lsn
)
SELECT (SELECT count(*) FROM pg_stat_replication) AS followers,
       (SELECT max(pg_wal_lsn_diff(head.lsn,replay_lsn)) FROM pg_stat_replication) AS replay_bytes,
       (SELECT count(*) FROM pg_replication_slots WHERE NOT active) AS inactive_slots,
       (SELECT max(pg_wal_lsn_diff(head.lsn,restart_lsn)) FROM pg_replication_slots) AS retained_bytes
FROM head;
COMMIT;
