-- Store each telemetry point once. The collectors read overlapping time windows, and until now every
-- read added the same points again. Of each point only the row that arrived last stays, because Azure
-- Monitor completes the newest time bucket after its first read.
-- Hourly rollups that were already built from repeated points stay as they are.
DO $$
BEGIN
    IF to_regclass('uq_azure_telemetry_series_point') IS NOT NULL THEN
        RETURN;
    END IF;

    -- Readers continue. Collectors wait, so no point can arrive between the cleanup and the key.
    LOCK TABLE azure_telemetry_series IN SHARE ROW EXCLUSIVE MODE;

    DELETE FROM azure_telemetry_series
    WHERE id IN (
        SELECT id FROM (
            SELECT id, row_number() OVER (
                PARTITION BY resource_id, metric_or_change_concept, valid_at, subscription_id,
                             COALESCE(change_digest, '')
                ORDER BY ingested_at DESC, id DESC
            ) AS copy
            FROM azure_telemetry_series
        ) ranked
        WHERE copy > 1
    );

    CREATE UNIQUE INDEX uq_azure_telemetry_series_point
        ON azure_telemetry_series (
            resource_id, metric_or_change_concept, valid_at, subscription_id, (COALESCE(change_digest, ''))
        );
END $$;
