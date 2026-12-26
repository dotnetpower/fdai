-- Migration Revision: 20261227_core_agent_event_seal
-- Down Revision: 20261225_core_agent_events
-- Owner: core-control-plane
-- Extracted SQL Blocks: 1

-- Statement 1
-- Core seals the events that let the isolated executor change a resource. The executor ignores an
-- approval without a valid seal, because every service of an installation can write to this table.
-- Events from before this change have no seal, so an open approval must be given again.
ALTER TABLE agent_event ADD COLUMN IF NOT EXISTS seal TEXT;
