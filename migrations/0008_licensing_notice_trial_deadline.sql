-- Bound Console observations to the original Trial deadline.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_attribute
        WHERE attrelid = 'licensing_entitlement_state'::regclass
            AND attname = 'trial_expires_at' AND NOT attisdropped
    ) THEN
        ALTER TABLE licensing_entitlement_state ADD COLUMN trial_expires_at TIMESTAMPTZ;
        UPDATE licensing_entitlement_state SET notice = 'not-activated' WHERE notice = 'none';
    END IF;
END;
$$;
