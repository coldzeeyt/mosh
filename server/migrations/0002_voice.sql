-- Voice channel settings. Bitrate in bits per second (8000..128000); user_limit 0 = unlimited.
ALTER TABLE channels ADD COLUMN bitrate INT NOT NULL DEFAULT 64000;
ALTER TABLE channels ADD COLUMN user_limit INT NOT NULL DEFAULT 0;
