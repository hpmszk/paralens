-- Migration: Change TIMESTAMP columns to TIMESTAMPTZ to match DateTime<Utc> type

-- Alter blocks.timestamp column
ALTER TABLE blocks 
ALTER COLUMN timestamp TYPE TIMESTAMPTZ USING timestamp AT TIME ZONE 'UTC';

-- Alter token_events.timestamp column
ALTER TABLE token_events 
ALTER COLUMN timestamp TYPE TIMESTAMPTZ USING timestamp AT TIME ZONE 'UTC';
