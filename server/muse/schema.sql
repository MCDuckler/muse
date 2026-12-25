-- muse schema. Applied idempotently at startup;each statement is idempotent.
create extension if not exists pg_trgm;
create extension if not exists unaccent;

create table if not exists users (
  id          serial primary key,
  name        text unique not null,
  created_at  timestamptz not null default now()
);

create table if not exists devices (
  id          serial primary key,
  user_id     int not null references users(id) on delete cascade,
  name        text not null,
  platform    text,
  token_hash  text unique not null,
  created_at  timestamptz not null default now(),
  last_seen   timestamptz
);

create table if not exists covers (
  id      serial primary key,
  sha256  text unique not null,
  w       int, h int,
  path    text not null,
  source  text
);

create table if not exists tracks (
  id            serial primary key,
  title         text not null,
  artists       text[] not null default '{}',
  album         text,
  duration_ms   int,
  isrc          text,
  mbid          text,
  release_year  int,
  cover_id      int references covers(id),
  source        text not null default 'youtube',   -- youtube | custom
  state         text not null default 'pending',   -- pending|downloading|ready|failed
  fail_reason   text,
  loudness_lufs real,
  gain_db       real,
  created_at    timestamptz not null default now(),
  norm_title    text generated always as (lower(regexp_replace(title,'[^[:alnum:] ]','','g'))) stored
);
create index if not exists tracks_norm_trgm on tracks using gin (norm_title gin_trgm_ops);
create index if not exists tracks_state_idx on tracks(state);

create table if not exists track_sources (
  track_id    int not null references tracks(id) on delete cascade,
  provider    text not null,          -- ytmusic | upload
  provider_id text not null,
  raw         jsonb not null default '{}',
  fetched_at  timestamptz not null default now(),
  primary key (provider, provider_id)
);
create index if not exists track_sources_track on track_sources(track_id);

create table if not exists media (
  id        serial primary key,
  track_id  int not null references tracks(id) on delete cascade,
  sha256    text not null,
  codec     text,
  bitrate   int,
  bytes     bigint not null,
  path      text not null,
  ready_at  timestamptz not null default now(),
  role      text not null default 'canonical',   -- canonical | original
  unique (track_id, sha256)
);

create table if not exists workers (
  id         serial primary key,
  name       text unique not null,
  arch       text,
  last_seen  timestamptz,
  leased     int not null default 0
);

create table if not exists jobs (
  id           serial primary key,
  kind         text not null,          -- ingest | meta | lyrics | sync
  payload      jsonb not null default '{}',
  state        text not null default 'pending',   -- pending|leased|done|failed
  attempts     int not null default 0,
  leased_by    text,
  leased_until timestamptz,
  error        text,
  created_at   timestamptz not null default now(),
  updated_at   timestamptz not null default now()
);
create index if not exists jobs_pending on jobs(kind, state, created_at);

create table if not exists playlists (
  id             serial primary key,
  owner_id       int not null references users(id) on delete cascade,
  name           text not null,
  kind           text not null default 'local',  -- local|spotify|ytmusic
  remote_id      text,
  sync_mode      text not null default 'off',
  last_synced_at timestamptz,
  created_at     timestamptz not null default now()
);
create table if not exists playlist_items (
  playlist_id int not null references playlists(id) on delete cascade,
  pos         int not null,
  track_id    int not null references tracks(id) on delete cascade,
  added_at    timestamptz not null default now(),
  primary key (playlist_id, pos)
);

create table if not exists queues (
  id           serial primary key,
  user_id      int not null references users(id) on delete cascade,
  name         text not null,
  cursor_index int not null default 0,
  position_ms  int not null default 0,
  shuffle      boolean not null default false,
  repeat       text not null default 'off',
  rev          int not null default 1,
  updated_at   timestamptz not null default now(),
  unique (user_id, name)
);
create table if not exists queue_items (
  queue_id int not null references queues(id) on delete cascade,
  pos      int not null,
  track_id int not null references tracks(id) on delete cascade,
  origin   text not null default 'user',   -- user|autoplay|radio
  primary key (queue_id, pos)
);

create table if not exists matches (
  remote_kind text not null,
  remote_id   text not null,
  track_id    int references tracks(id) on delete set null,
  confidence  real,
  method      text,
  decided_by  text,
  primary key (remote_kind, remote_id)
);


-- What the audio engine did on somebody's phone, sent up when the app comes back to
-- the front. "It stops when I switch to another app" is not a bug report anybody can
-- act on, and the interesting minute is always the one with the screen off — so the
-- phone writes it down (see PlaybackLog) and this is where it lands, rather than being
-- read aloud from a screenshot.
create table if not exists playback_reports (
  id      bigserial primary key,
  user_id int not null references users(id) on delete cascade,
  device  text,
  build   text,
  at      timestamptz not null default now(),
  lines   text not null
);

create index if not exists playback_reports_recent
  on playback_reports(user_id, at desc);

-- A queue that keeps going: a song, a record or an artist, and everything the machine
-- thinks belongs next to it. The queue is the station — everything a queue can do a
-- station can do — and this is what it was made from, so it can be asked for more.
create table if not exists stations (
  id          serial primary key,
  queue_id    int references queues(id) on delete cascade,      -- the old shape
  playlist_id int references playlists(id) on delete cascade,   -- the station itself
  owner_id    int not null references users(id) on delete cascade,
  kind        text not null,
  seed_track  int references tracks(id) on delete set null,
  seed_text   text,
  name        text not null,
  created_at  timestamptz not null default now(),
  updated_at  timestamptz not null default now()
);

create table if not exists listens (
  id         bigserial primary key,
  user_id    int not null references users(id) on delete cascade,
  track_id   int not null references tracks(id) on delete cascade,
  started_at timestamptz not null default now(),
  ms_played  int not null default 0,
  completed  boolean not null default false
);

-- Recently played, newest first, for one person. It was a sequential scan and a sort
-- of every listen ever recorded to draw one screen.
create index if not exists listens_recent on listens(user_id, started_at desc);

-- A linked provider account, per muse user. Tokens live here rather than in the
-- config file, because they belong to a person and expire.
create table if not exists provider_accounts (
  user_id       int not null references users(id) on delete cascade,
  provider      text not null,
  display_name  text,
  account_id    text,
  access_token  text,
  refresh_token text,
  expires_at    timestamptz,
  linked_at     timestamptz not null default now(),
  primary key (user_id, provider)
);

-- Entries in a mirrored playlist that could not be matched to anything we can play.
-- Kept so the app can say which songs are missing and why, rather than quietly
-- returning a shorter playlist than the one on Spotify.
create table if not exists playlist_unmatched (
  playlist_id int not null references playlists(id) on delete cascade,
  pos         int not null,
  remote_id   text,
  title       text,
  artists     text[],
  reason      text,
  primary key (playlist_id, pos)
);

create table if not exists lyrics (
  track_id   int primary key references tracks(id) on delete cascade,
  synced     text,
  plain      text,
  source     text,
  fetched_at timestamptz not null default now()
);

-- ---------------------------------------------------------------------------
-- Additive migrations. They run after every create above, because an ALTER
-- placed next to the column it adds would execute before its table exists.
-- ---------------------------------------------------------------------------
alter table covers add column if not exists color text;
alter table tracks add column if not exists fail_code text;
alter table media add column if not exists role text not null default 'canonical';
alter table tracks add column if not exists fingerprint text;
alter table tracks add column if not exists discovered_via text not null default 'user';
-- A mix: what the booth did between the songs of this playlist, so it can be done
-- again. Null for an ordinary playlist. See app/lib/src/state/booth/automix.dart.
alter table playlists add column if not exists mix jsonb;
alter table jobs add column if not exists next_attempt_at timestamptz not null default now();
alter table matches add column if not exists remote_title text;
alter table matches add column if not exists remote_artists text[];
alter table matches add column if not exists decided_at timestamptz not null default now();

create index if not exists jobs_pending_next on jobs(kind, state, next_attempt_at);
create index if not exists media_sha_idx on media(sha256);
alter table playlists add column if not exists source_name text;
alter table playlists add column if not exists last_error text;
-- Accounts live in the database, with muse.toml as the seed rather than the source of
-- truth: adding someone should not mean editing a file and restarting the server.
alter table users add column if not exists pw_hash text;
alter table users add column if not exists created_by int references users(id);

-- A one-time code so someone can set their own password. You should not have to know
-- another person's password in order to give them an account.
create table if not exists invites (
  code       text primary key,
  created_by int not null references users(id) on delete cascade,
  note       text,
  created_at timestamptz not null default now(),
  expires_at timestamptz not null,
  used_at    timestamptz,
  used_by    int references users(id)
);

-- Downloads are managed, not just queued. Priority so a track you are about to play
-- jumps a 200-track backfill; a batch so a playlist import reads as one thing rather
-- than two hundred anonymous rows.
alter table jobs add column if not exists priority int not null default 100;
alter table jobs add column if not exists batch_id text;
alter table jobs add column if not exists batch_label text;
create index if not exists jobs_batch on jobs(batch_id);
create index if not exists jobs_queue_order on jobs(kind, state, priority, created_at);

-- Server-wide switches that outlive a restart. Pausing downloads is the only one so
-- far, and it belongs in the database rather than in a process that gets redeployed.
create table if not exists settings (
  key   text primary key,
  value text,
  set_at timestamptz not null default now()
);

-- Jobs enqueued before batches existed still belong to an import. Tag them from the
-- mirrored playlist their track came from, so a queue that is already 1300 deep reads
-- as a handful of playlists instead of an anonymous wall. Only tracks discovered by a
-- sync are touched: a track you asked for yourself stays unlabelled and ahead.
update jobs j set batch_id = b.batch_id, batch_label = b.label
  from (select distinct on (pi.track_id) pi.track_id,
               'spotify:' || p.remote_id as batch_id,
               'Spotify · ' || p.name    as label
          from playlist_items pi
          join playlists p on p.id = pi.playlist_id
          join tracks t on t.id = pi.track_id
         where p.kind = 'spotify' and t.discovered_via = 'sync'
         order by pi.track_id, p.id) b
 where j.kind = 'ingest' and j.batch_id is null
   and j.state in ('pending', 'leased', 'failed')
   and (j.payload->>'track_id')::int = b.track_id;

-- A jam: one queue, several people, from wherever they are. The host's queue is the
-- record box everyone is reaching into; membership is what lets a guest reach in.
create table if not exists jams (
  id           serial primary key,
  code         text unique not null,
  host_id      int not null references users(id) on delete cascade,
  queue_id     int not null references queues(id) on delete cascade,
  guests_can_add   boolean not null default true,
  guests_can_skip  boolean not null default true,
  created_at   timestamptz not null default now(),
  ended_at     timestamptz
);
create index if not exists jams_live on jams(host_id) where ended_at is null;

create table if not exists jam_members (
  jam_id    int not null references jams(id) on delete cascade,
  user_id   int not null references users(id) on delete cascade,
  joined_at timestamptz not null default now(),
  last_seen timestamptz not null default now(),
  primary key (jam_id, user_id)
);

-- Skipping is the one thing a guest can do to what everyone else is hearing, so it is
-- a vote rather than a button.
create table if not exists jam_skip_votes (
  jam_id   int not null references jams(id) on delete cascade,
  track_id int not null references tracks(id) on delete cascade,
  user_id  int not null references users(id) on delete cascade,
  voted_at timestamptz not null default now(),
  primary key (jam_id, track_id, user_id)
);

-- Who put this on. In a jam that is the difference between a queue and an argument.
alter table queue_items add column if not exists added_by int references users(id);

-- What each device is doing, so the others can say so and take over from it.
--
-- One account, several devices — a phone, a browser at a desk, a tablet on a shelf —
-- and until now they only shared a queue: two of them could play the same music at
-- once, each unaware of the other, and moving from one to the other meant finding your
-- place again by hand. These few columns are what a device says about itself, and they
-- are what makes "play this here instead" a thing the app can offer.
alter table devices add column if not exists kind text;
alter table devices add column if not exists playing boolean not null default false;
alter table devices add column if not exists track_id int
      references tracks(id) on delete set null;
alter table devices add column if not exists queue_id int
      references queues(id) on delete set null;
alter table devices add column if not exists position_ms int not null default 0;
alter table devices add column if not exists state_at timestamptz;

-- A name for the row itself.
--
-- A queue can hold the same song twice, and a row was only ever identified by its
-- position — which every insert above it changes. So the player, told the queue had
-- changed, could only look for "the copy nearest where I was", and with two copies
-- equally near it took the earlier one: playback slid from the second copy back to the
-- first and played the same song again. This is the one thing about a row that does
-- not move when the rows around it do.
alter table queue_items add column if not exists item_id bigserial;

-- A mirrored library can be much bigger than the disk it would land on. Twelve thousand
-- liked songs are a list worth having long before they are forty gigabytes worth having,
-- so a big mirror records what is in it and fetches the audio when somebody plays it.
alter table playlists add column if not exists download_mode text not null default 'all';

-- Whose library a track is in.
--
-- The catalog is shared on purpose: one download serves everybody, and a second person
-- adding the same song should get it instantly rather than queue a second copy of the
-- same file. But "the library" is a personal thing, and it was showing every track on
-- the box to every account — one person's twelve thousand mirrored songs buried
-- everyone else's.
create table if not exists library_items (
  user_id  int not null references users(id) on delete cascade,
  track_id int not null references tracks(id) on delete cascade,
  added_at timestamptz not null default now(),
  primary key (user_id, track_id)
);
create index if not exists library_items_recent on library_items(user_id, added_at desc);

-- Which playlists hold a given song. The primary key answers "what is on this
-- playlist"; this answers the other direction, which is what the add-to-playlist
-- ticks, the favourites lookup and the library trigger all ask.
create index if not exists playlist_items_track on playlist_items(track_id);

-- Membership is recorded by the database rather than by each caller.
--
-- Tracks are attached to people in thirteen places across seven modules — playlist
-- imports, queue edits, jam adds, radio, search-and-download — and a rule enforced in
-- thirteen places is a rule that will be missed in the fourteenth. A trigger on the
-- tables that say "this track is this person's" cannot be bypassed.
--
-- What makes a song somebody's: a playlist of theirs, or having heard it. Not a queue:
-- a radio writes fifty songs ahead, and most of them are never played. Nor a station's
-- list, which the machine writes.
create or replace function library_note_playlist_item() returns trigger as $$
begin
  insert into library_items(user_id, track_id)
  select p.owner_id, new.track_id from playlists p
   where p.id = new.playlist_id and p.kind <> 'station'
  on conflict do nothing;
  return new;
end $$ language plpgsql;

-- Heard: three seconds of it, as the desktop counts it. Less is a skip.
create or replace function library_note_listen() returns trigger as $$
begin
  if not new.completed and coalesce(new.ms_played, 0) < 3000 then
    return new;
  end if;
  insert into library_items(user_id, track_id) values (new.user_id, new.track_id)
  on conflict do nothing;
  return new;
end $$ language plpgsql;

drop trigger if exists library_from_playlist on playlist_items;
create trigger library_from_playlist after insert on playlist_items
  for each row execute function library_note_playlist_item();

drop trigger if exists library_from_queue on queue_items;
drop function if exists library_note_queue_item();

drop trigger if exists library_from_listen on listens;
create trigger library_from_listen after insert on listens
  for each row execute function library_note_listen();

-- Seed once, from everything that was already attached to somebody. Guarded on the
-- table being empty so that removing something from your library stays removed —
-- otherwise the next restart would put it back.
insert into library_items(user_id, track_id, added_at)
select owner, track_id, min(at)
  from (
    select p.owner_id as owner, i.track_id, i.added_at as at
      from playlists p join playlist_items i on i.playlist_id = p.id
     where p.kind <> 'station'
    union all
    select l.user_id, l.track_id, l.started_at from listens l
     where l.completed or l.ms_played >= 3000
  ) seed
 where not exists (select 1 from library_items)
 group by owner, track_id
on conflict do nothing;

-- Answers from a metadata service, kept for a while.
--
-- An album page asks the same question every time it is opened, and the answer changes
-- about as often as the album does. Caching it is the difference between a screen that
-- opens instantly and one that waits on somebody else's server — and it keeps a library
-- of thousands of albums from turning into thousands of requests.
create table if not exists remote_cache (
  key        text primary key,
  body       jsonb not null,
  fetched_at timestamptz not null default now()
);
create index if not exists remote_cache_age on remote_cache(fetched_at);

-- Artists somebody follows, and the records those artists have put out. Following is
-- per person; the releases are a fact about the artist, so they are shared.
create table if not exists artist_follows (
  user_id    int not null references users(id) on delete cascade,
  provider   text not null default 'deezer',
  remote_id  text not null,
  name       text not null,
  image      text,
  created_at timestamptz not null default now(),
  checked_at timestamptz,
  primary key (user_id, provider, remote_id)
);

create table if not exists artist_releases (
  provider     text not null default 'deezer',
  artist_id    text not null,
  album_id     text not null,
  title        text not null,
  artist       text not null,
  cover        text,
  release_date date,
  record_type  text,
  tracks       int,
  first_seen   timestamptz not null default now(),
  primary key (provider, album_id)
);
create index if not exists artist_releases_by_artist
  on artist_releases(provider, artist_id, release_date desc);

-- What each person has already scrolled past, so "new" means new to you.
create table if not exists feed_seen (
  user_id  int not null references users(id) on delete cascade,
  provider text not null default 'deezer',
  album_id text not null,
  seen_at  timestamptz not null default now(),
  primary key (user_id, provider, album_id)
);

-- Who is allowed to change things that belong to everybody.
--
-- There were no roles, which was fine while there was one person; with three it means
-- anyone can reset anyone's password. Named in the config rather than promoted from
-- inside the app: an account that can make itself an admin is not a role.
alter table users add column if not exists is_admin boolean not null default false;
update users set is_admin = true where name in ('chris', 'joe');

-- Skipping is the one thing a guest can do to what everybody else is hearing, so it
-- starts off. A host who wants a democracy can turn it on; a host who just wants to
-- play records for people should not have to discover the setting first.
-- Legacy: a jam used to have rules — who could add, who could vote to skip. It has
-- none now (everybody in the room can add and can work the controls), so these two
-- columns are read by nothing. Left in place rather than dropped: an old row costs
-- nothing, and dropping columns from a live table to tidy up is not worth it.

-- What the host's player is doing, so everybody else can do the same.
--
-- A jam used to be a shared *queue* and nothing else: guests could add songs and vote,
-- but nobody's play button reached anybody else, so "listening together" meant two
-- people playing the same list at different points in it. This is the transport, kept
-- as one row per jam and stamped with the moment it was true, so a device that reads it
-- late can work out where the music has got to since.
create table if not exists jam_playback (
  jam_id      int primary key references jams(id) on delete cascade,
  track_id    int references tracks(id) on delete set null,
  position_ms int not null default 0,
  playing     boolean not null default false,
  at          timestamptz not null default now()
);

-- Pictures somebody chose: a profile photo, a cover for a playlist that should not be
-- the one drawn from its contents. Both are a signature rather than a path — the file
-- is named from it, so a changed picture is a changed URL and nothing caches wrongly.
-- Which *row* of the queue is playing, not only which song: a queue can hold a song
-- twice, and a guest told only the song lands on whichever copy is nearer. And the
-- host's own count of its reports, so one that arrives late — a heartbeat overtaken by
-- the skip that came after it — is dropped rather than dragging the room back.
alter table jam_playback add column if not exists item_id int;
alter table jam_playback add column if not exists seq bigint;
alter table devices add column if not exists item_id int;

alter table users add column if not exists avatar_sig text;
alter table playlists add column if not exists cover_sig text;

-- The back of a record, drawn on.
--
-- Every sleeve has a bare cardboard back, and the player turns records over. What is
-- written there belongs to whoever owns the board: yours is yours, and a jam's is the
-- host's — everybody in the room draws on the record the host is playing, the way a
-- sleeve going round a table collects everybody's handwriting rather than each person
-- getting their own copy.
--
-- One row per stroke rather than one per board. A stroke is small, arrives complete,
-- and can be undone on its own; a single blob per board would have every drawer in a
-- jam overwriting each other's last second of work.
create table if not exists sleeve_marks (
  id          bigserial primary key,
  track_id    int not null references tracks(id) on delete cascade,
  -- Whose board this is. Not who drew: in a jam those differ, and that is the point.
  owner_id    int not null references users(id) on delete cascade,
  author_id   int not null references users(id) on delete cascade,
  -- The client's own id for the stroke, so a stroke still being drawn can be updated
  -- in place as it grows rather than arriving forty times as forty strokes.
  stroke_id   text not null,
  ink         int not null default 0,
  width       real not null default 1.0,
  -- x,y,x,y… in the sleeve's own square, 0 to 1, so it draws at any size.
  points      real[] not null,
  done        boolean not null default false,
  at          timestamptz not null default now(),
  unique (owner_id, track_id, stroke_id)
);

create index if not exists sleeve_marks_board
  on sleeve_marks(owner_id, track_id, id);

-- ---------------------------------------------------------------- other people
--
-- Somebody else's playlist, kept in your own library. A save rather than a copy: the
-- list stays theirs, and what you see is whatever is on it now — which is the point of
-- saving a friend's playlist rather than taking a snapshot of it.
create table if not exists playlist_saves (
  user_id     int not null references users(id) on delete cascade,
  playlist_id int not null references playlists(id) on delete cascade,
  saved_at    timestamptz not null default now(),
  primary key (user_id, playlist_id)
);
create index if not exists playlist_saves_mine
  on playlist_saves(user_id, saved_at desc);

-- Whether anybody else may add to it and take things off it. Off by default: a shared
-- list is a decision the person whose list it is makes, once, out loud.
alter table playlists add column if not exists open_edit boolean not null default false;

-- Scrobbling: telling a listening diary elsewhere what was played here. ListenBrainz
-- takes a token a person pastes in — no app registration, no redirect — which is why it
-- comes first. The token is theirs and stays on this row; it is never handed back out.
alter table users add column if not exists listenbrainz_token text;
alter table users add column if not exists listenbrainz_name text;

-- What is owed to the diary. A row per listen worth reporting, marked when it has gone:
-- the service being down for an evening should cost nothing, and "did that one get
-- there" should have an answer.
create table if not exists scrobbles (
  listen_id bigint primary key references listens(id) on delete cascade,
  user_id   int not null references users(id) on delete cascade,
  sent_at   timestamptz,
  attempts  int not null default 0,
  error     text
);
create index if not exists scrobbles_owed on scrobbles(user_id) where sent_at is null;

-- How fast a song goes, once it has been listened to by beats.py. Kept on the row —
-- the beats themselves are on disk beside the audio — so that songs can one day be
-- ordered and chosen by it without opening a file per song.
alter table tracks add column if not exists bpm real;

-- When a song was listened to for its beats, whether or not it turned out to have any:
-- a song with no pulse has no tempo, and must not be listened to again every night.
alter table tracks add column if not exists analysed_at timestamptz;

-- A computer that fetches music for the house. The downloader used to be one machine
-- holding the server's own secret — the same secret that signs every stream key, which
-- can therefore never be put in an app or on anybody else's computer. A device is
-- instead *allowed* to fetch, by an admin, and proves who it is with the token it
-- already signs in with. `ingest_asked_at` is somebody offering their computer and
-- waiting to be told yes.
alter table devices add column if not exists can_ingest boolean not null default false;
alter table devices add column if not exists ingest_asked_at timestamptz;

-- The pool. Every desktop app fetches and takes records apart for the whole house,
-- unless its owner has switched that off (it then leases nothing) or an admin has
-- blocked it. `can_ingest` and `ingest_asked_at` above are what this replaced: asking
-- and being told yes is no longer how a computer joins. `pool` is what the device last
-- said about itself — what it will do, its graphics card, its cores, its version —
-- read by the pool screen and by the lease (a split goes to the best machine first).
alter table devices add column if not exists pool_blocked boolean not null default false;
alter table devices add column if not exists pool jsonb;
alter table devices add column if not exists pool_at timestamptz;

-- A record's parts, taken apart by a computer in the pool and kept here for every
-- other one: one file per part, named by the audio's hash so a second copy of the same
-- song shares them. `version` is the separator's (2: SCNet Small, trained); `device_id`
-- and `seconds` say who made it and how long it took, for the pool screen.
create table if not exists track_parts (
  sha256     text not null,
  name       text not null,
  version    int  not null,
  path       text not null,
  bytes      bigint,
  device_id  int references devices(id) on delete set null,
  seconds    real,
  created_at timestamptz not null default now(),
  primary key (sha256, name, version)
);

-- A playlist whose songs are all taken apart by the pool as they arrive — a DJ's crate,
-- ready to be mixed in parts on any computer, a phone included.
alter table playlists add column if not exists auto_split boolean not null default false;

-- What the booth did between two records and what the person thought of it: every
-- mix the automix made, every time a hand steered it, and a thumb up or down after —
-- the ground the planner's weights can one day be fitted on. See routes_booth.py.
create table if not exists mix_feedback (
  id          serial primary key,
  user_id     integer references users(id) on delete set null,
  device_id   integer references devices(id) on delete set null,
  at          timestamptz not null default now(),
  event       text not null,            -- mix | rating | steer | replay
  from_track  integer,
  to_track    integer,
  kind        text,
  bars        integer,
  shift       real,
  out_ms      integer,
  in_ms       integer,
  rating      integer,                  -- -1, 0, 1
  detail      jsonb not null default '{}'
);
create index if not exists mix_feedback_pair on mix_feedback(from_track, to_track);

-- What the booth's planner reads of a record when it looks for a partner across the
-- whole library, one row a record, written whenever a record's analysis is served or
-- by `python -m muse.cli traits`: its tempo, its key on the wheel and how sure, its
-- loudness, how it sounds (analysis.sound_of), how much of it is sung, and how loud it
-- is where a mix would go out of it and come into it. See traits.py.
create table if not exists track_traits (
  track_id       integer primary key references tracks(id) on delete cascade,
  bpm            real,
  camelot        text,
  key_confidence real not null default 0,
  lufs           real,
  sound          jsonb,
  sung           real,
  in_db          real,
  out_db         real,
  updated_at     timestamptz not null default now()
);

-- Where a hand said a record should leave and come in, kept for good: the booth's
-- automix goes by these before anything the analysis says (AutoMix.outPoint /
-- inPoint), because a cue point is a property of the record, not of the night —
-- different DJs agree within sixteen bars 86 % of the time (Kim et al. 2020).
create table if not exists track_cues (
  track_id   integer primary key references tracks(id) on delete cascade,
  out_ms     integer,
  in_ms      integer,
  set_by     integer references users(id) on delete set null,
  updated_at timestamptz not null default now()
);
alter table tracks add column if not exists beats_version int;
-- The pads a record comes with in the booth (hot cues 1–8), where a hand moved them
-- from the ones the booth would put there itself: {"2": 61234} a pad set by hand,
-- {"3": null} a pad a hand cleared. A pad not named is the booth's to place.
alter table track_cues add column if not exists pads jsonb not null default '{}';

-- The cue check: records a DJ listened to in the booth and said whether the house had
-- them right — the grid (`grid`: ok | double | half | off | one | other) and the pads
-- as they were left (`pads`: {"1": {"ms": 61234, "auto": true}, …}; auto = the booth's
-- own place, kept). The ground truth the cue and grid rules are measured against.
create table if not exists cue_checks (
  user_id    int not null references users(id) on delete cascade,
  track_id   int not null references tracks(id) on delete cascade,
  grid       text,
  pads       jsonb not null default '{}',
  note       text,
  beats_version int,
  checked_at timestamptz not null default now(),
  primary key (user_id, track_id)
);

-- What YouTube Music plays after a song, kept: every watch playlist the house asks
-- for is written down here, one row a song it offered, so the next question about the
-- same seed is answered from the disk and the answers pile up into a map of what goes
-- with what. `meta` is enough of the offered song to show it before it is fetched.
-- See recommend.py.
create table if not exists radio_edges (
  seed_video text not null,
  video      text not null,
  rank       int not null,
  meta       jsonb not null default '{}',
  seen_at    timestamptz not null default now(),
  primary key (seed_video, video)
);
create index if not exists radio_edges_video on radio_edges(video);

-- The radio songs fetched before there was such a table still say which seed they came
-- from; they are the first of it. Rank unknown, so put at the back.
insert into radio_edges(seed_video, video, rank, seen_at)
select s.raw->>'radio_seed', s.provider_id, 40, s.fetched_at
  from track_sources s
 where s.provider = 'ytmusic' and s.raw ? 'radio_seed'
   and s.raw->>'radio_seed' <> s.provider_id
on conflict do nothing;

-- "Not for me": a song somebody waved away from what was offered to them, never
-- offered to them again. `key` is `t:<track id>` or `v:<YouTube Music id>` — what
-- was offered is not always in the catalog yet.
create table if not exists rec_dismissals (
  user_id int not null references users(id) on delete cascade,
  key     text not null,
  at      timestamptz not null default now(),
  primary key (user_id, key)
);

-- How far a station reaches past what is already here: 0 is only the library, 1 is
-- only songs new to it. See recommend.py.
alter table stations add column if not exists fresh real not null default 0.5;

-- How a screen reaches this device's DJ booth board directly: the port, the token and
-- the addresses to try on the local network. Said with every device report while the
-- booth offers one, null otherwise. See the app's state/booth/board/link_server.
alter table devices add column if not exists board_link jsonb;

-- The DJ booth's board: one person's own short sounds (a few seconds dropped on a
-- pad, or cut out of a record), kept apart from the catalogue's tracks, and the board
-- that holds them — one JSON document per person with a revision, like a queue's.
-- See routes_samples.py.
create table if not exists samples (
  id          serial primary key,
  user_id     int not null references users(id) on delete cascade,
  name        text not null,
  sha256      text not null,
  path        text not null,
  bytes       bigint not null,
  duration_ms int not null default 0,
  shape       jsonb not null default '[]',
  origin      jsonb not null default '{}',
  created_at  timestamptz not null default now()
);
create index if not exists samples_user on samples(user_id, created_at desc);

-- The house's own sounds: a sample every account can hear, fetch and put on a pad —
-- the shelf of horns, drops and memes loaded with `python -m muse.cli housesamples`.
-- Still kept by whoever loaded it, and only they rename or remove one.
alter table samples add column if not exists house boolean not null default false;
create index if not exists samples_house on samples(id) where house;

create table if not exists boards (
  user_id    int primary key references users(id) on delete cascade,
  doc        jsonb not null,
  rev        int not null default 1,
  updated_at timestamptz not null default now()
);

-- The show's shared snapshots (routes_show.py): a set of the combination selector's
-- rules, named, that every account lists and may switch to and save over (with a
-- revision, as a board); kept by whoever shared it, who alone takes it away.
create table if not exists show_snapshots (
  id         serial primary key,
  user_id    int not null references users(id) on delete cascade,
  name       text not null,
  doc        jsonb not null,
  rev        int not null default 1,
  updated_by int references users(id) on delete set null,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

-- Discover (discover.py): genres followed beside artists, the news in each, the
-- lists made for a person overnight, and what the weekly one has offered before so
-- it does not come round again.
create table if not exists genre_follows (
  user_id    int not null references users(id) on delete cascade,
  genre      text not null,
  created_at timestamptz not null default now(),
  primary key (user_id, genre)
);

-- Shared, like artist_releases: a record is news for a genre whoever follows it.
create table if not exists genre_releases (
  genre              text not null,
  release_mbid       text not null,
  release_group_mbid text,
  title              text not null,
  artist             text not null,
  artist_mbids       text[] not null default '{}',
  release_date       date,
  record_type        text,
  listens            int not null default 0,
  cover              text,
  deezer_album_id    text,
  looked_up_at       timestamptz,
  first_seen         timestamptz not null default now(),
  primary key (genre, release_mbid)
);
create index if not exists genre_releases_recent on genre_releases(genre, release_date desc);

create table if not exists made_lists (
  user_id   int not null references users(id) on delete cascade,
  slug      text not null,              -- weekly | daily:N | radar | repeat | again | house | sleep | trend:G
  name      text not null,
  blurb     text not null default '',
  track_ids int[] not null default '{}',
  ordinal   int not null default 0,
  meta      jsonb not null default '{}',
  built_at  timestamptz not null default now(),
  primary key (user_id, slug)
);

create table if not exists made_history (
  user_id    int not null references users(id) on delete cascade,
  track_id   int not null references tracks(id) on delete cascade,
  offered_at timestamptz not null default now(),
  primary key (user_id, track_id)
);

-- How a playlist is shown: newest added first unless its owner says otherwise. `manual`
-- is the hand order (pos), the only one that can be dragged. See routes_library.
alter table playlists add column if not exists sort text not null default 'added_desc';

-- A followed Bandcamp page may be a label rather than an act; the list says which.
alter table artist_follows add column if not exists is_label boolean not null default false;

-- One artist, however their name was typed — but not two artists with the same letters.
-- Case, spaces, quotes and invisible characters are nobody's intent; dots and other
-- marks inside a name are: "M.O.O.N." is not "Moon" and "H.E.R." is not "Her". A name
-- made only of symbols keeps itself rather than folding to nothing and merging with
-- every other such name. Mirrored in Python by routes_browse.fold.
create or replace function artist_key(name text) returns text
language sql immutable strict as $$
  select coalesce(nullif(
    regexp_replace(
      regexp_replace(
        regexp_replace(lower(normalize(name, NFKC)),
                       '[\s''"’‘“”`´' || chr(8203) || chr(8204) || chr(8205) || chr(8288)
                       || chr(65279) || chr(173) || ']+', '', 'g'),
        '^[^[:alnum:]]+', ''),
      '[^[:alnum:]]+$', ''), ''), lower(name))
$$;

-- A Bandcamp record's id is its page. The music page's script hands most of them over
-- relative — "/album/r4" — and they were kept that way, which is a record on every
-- label at once and a page nothing could open. Made whole against the page that
-- listed them; anything left relative is read again on the next poll.
insert into feed_seen(user_id, provider, album_id, seen_at)
select s.user_id, 'bandcamp', rtrim(r.artist_id, '/') || r.album_id, s.seen_at
  from feed_seen s
  join artist_releases r on r.provider = 'bandcamp' and r.album_id = s.album_id
 where s.provider = 'bandcamp' and s.album_id like '/%'
on conflict do nothing;
delete from feed_seen where provider = 'bandcamp' and album_id like '/%';
update artist_releases r set album_id = rtrim(r.artist_id, '/') || r.album_id
 where r.provider = 'bandcamp' and r.album_id like '/%'
   and not exists (select 1 from artist_releases x
                    where x.provider = 'bandcamp'
                      and x.album_id = rtrim(r.artist_id, '/') || r.album_id);
delete from artist_releases where provider = 'bandcamp' and album_id like '/%';

-- Where a mirrored playlist's picture came from, beside its signature: a refresh that
-- finds the same address has the same picture and need not download it to find out.
alter table playlists add column if not exists cover_src text;

-- Folders: the divider cards in the record box. Yours, not the playlist's — a friend's
-- list kept in your library can be filed too, so where a list sits is a row per person
-- (playlist_places), and a folder is a row of its own. One level is drawn for now; the
-- parent is there for when two are wanted.
create table if not exists playlist_folders (
  id         serial primary key,
  user_id    int not null references users(id) on delete cascade,
  parent_id  int references playlist_folders(id) on delete cascade,
  name       text not null,
  pos        int not null default 0,
  created_at timestamptz not null default now()
);
create index if not exists playlist_folders_user on playlist_folders(user_id, parent_id, pos);
create table if not exists playlist_places (
  user_id        int not null references users(id) on delete cascade,
  playlist_id    int not null references playlists(id) on delete cascade,
  folder_id      int references playlist_folders(id) on delete set null,
  pos            int not null default 0,
  pinned         boolean not null default false,
  last_opened_at timestamptz,
  primary key (user_id, playlist_id)
);
create index if not exists playlist_places_folder on playlist_places(user_id, folder_id, pos);

-- How a record moves, beside how it sounds (traits.py): how sure the beat tracker was
-- that it has a pulse at all, and how far its beats stand out of what is between them
-- — a drum kit, or none. With its loudness, what the sleep mix (sleep.py) knows a calm
-- record by. Filled from the analyses on disk by `python -m muse.cli traits`.
alter table track_traits add column if not exists pulse real;
alter table track_traits add column if not exists punch real;

-- The person's clock, as their app last said it (minutes from UTC): what "night" is
-- for them, for the songs they play to wind down. Null until an app has said.
alter table users add column if not exists utc_offset_min int;

-- Not for me: a song somebody said no to. Never offered to them again, and counted
-- against its artist in their taste (recommend.taste).
create table if not exists track_dislikes (
  user_id  int not null references users(id) on delete cascade,
  track_id int not null references tracks(id) on delete cascade,
  at       timestamptz not null default now(),
  primary key (user_id, track_id)
);

-- Songs fetched through a phone's open door (exits.py): one row each, so whether the
-- server could pull the audio itself, or it had to come through the phone, is a number
-- and not a guess.
create table if not exists exit_fetches (
  id          bigserial primary key,
  at          timestamptz not null default now(),
  device_id   int references devices(id) on delete set null,
  track_id    int,
  network     text,
  outcome     text not null,       -- ready | handed_back | cooling | failed | lost
  resolve_ms  int,
  direct      boolean,             -- the server pulled the audio itself
  relayed     boolean,             -- the audio came through the phone
  exit_bytes  bigint,              -- what crossed the phone, both ways
  error       text
);
create index if not exists exit_fetches_at on exit_fetches(at);

-- A song the phone fetched itself and handed in, rather than one carried through it.
alter table exit_fetches add column if not exists phone_pulled boolean;

-- A station is a playlist the machine writes (stations.py, 2026-10-06), not a queue:
-- the row points at its playlist, and a queue made from a station points back at it.
-- Stations of the old shape are carried over at start-up (stations.adopt_queues).
alter table stations add column if not exists id serial;
alter table stations add column if not exists playlist_id int references playlists(id) on delete cascade;
alter table stations add column if not exists updated_at timestamptz not null default now();
do $$
begin
  if exists (select 1 from pg_constraint c
              join pg_attribute a on a.attrelid = c.conrelid and a.attnum = any(c.conkey)
             where c.conrelid = 'stations'::regclass and c.contype = 'p' and a.attname = 'queue_id') then
    alter table stations drop constraint stations_pkey;
    alter table stations add primary key (id);
  end if;
end $$;
alter table stations alter column queue_id drop not null;
create unique index if not exists stations_playlist_key on stations(playlist_id);
create unique index if not exists stations_queue_key on stations(queue_id);
alter table queues add column if not exists station_id int references stations(id) on delete set null;

-- How loud each record is, as this box measured it (loudness.py): its true peak too, when
-- it was measured and by which version of the measure (null: never by the box — a number
-- a computer in the pool handed in, or none).
alter table tracks add column if not exists true_peak_db real;
alter table tracks add column if not exists loudness_at timestamptz;
alter table tracks add column if not exists loudness_version int;

-- Where a listen came from (2026-12-12): which surface put the song on — a station, a
-- made list, a playlist, the booth — and which one of them, and where in it. Null for
-- the clients from before, which said nothing. What lets a recommendation be judged by
-- whether it was played through rather than by what a hidden fifth of a list recovers.
alter table listens add column if not exists source text;
alter table listens add column if not exists source_id text;
alter table listens add column if not exists pos int;
create index if not exists listens_source on listens(source, started_at desc) where source is not null;

-- What a recommendation surface put in front of somebody, and in what place: the other
-- half of "was it played". A song is a track here or, not here yet, a YouTube Music id.
-- Kept half a year (discover.poll prunes).
create table if not exists rec_impressions (
  id        bigserial primary key,
  user_id   int not null references users(id) on delete cascade,
  surface   text not null,
  track_id  int references tracks(id) on delete cascade,
  video_id  text,
  rank      int not null,
  kind      text,
  lead      text,
  score     real,
  at        timestamptz not null default now()
);
create index if not exists rec_impressions_user on rec_impressions(user_id, at desc);
create index if not exists rec_impressions_track on rec_impressions(user_id, track_id);

-- What Spotify granted a link (2026-12-12): a link made before the listening scopes were
-- asked for (user-top-read, user-read-recently-played) answers 403 to them, and only
-- linking again fixes it — so the app can say so (spotify.account's needs_relink).
alter table provider_accounts add column if not exists scope text;

-- Acts that go with acts, as other services know it (kin.py, 2026-12-12): Deezer's
-- related artists first. Keyed by lower-cased name, as tracks.artists are matched.
-- `score` falls with the rank the service gave; `other_name` is the name as it wrote it.
create table if not exists artist_kin (
  artist     text not null,
  other      text not null,
  source     text not null,
  score      real not null,
  other_name text,
  seen_at    timestamptz not null default now(),
  primary key (artist, other, source)
);
create index if not exists artist_kin_other on artist_kin(other);

-- Which acts a service was asked about, and whether it knew them: what is not asked
-- again for a while, found or not.
create table if not exists kin_asked (
  artist   text not null,
  source   text not null,
  found    boolean not null,
  asked_at timestamptz not null default now(),
  primary key (artist, source)
);

-- MusicBrainz recording ids for the catalog (mbids.py, 2026-12-12): asked of
-- ListenBrainz's metadata lookup by artist and title, in batches; which songs were
-- asked, found or not, so they are not asked again for a while.
create index if not exists tracks_mbid on tracks(mbid) where mbid is not null;
create table if not exists mbid_asked (
  track_id int primary key references tracks(id) on delete cascade,
  found    boolean not null,
  asked_at timestamptz not null default now()
);

-- Songs that go with songs, as ListenBrainz's listeners play them in one sitting
-- (kin.py, similar recordings). `mbid` is the other song's recording; `track_id` the
-- song here it is, when it is here; `meta` enough to name it when it is not.
create table if not exists song_kin (
  seed     int not null references tracks(id) on delete cascade,
  mbid     text not null,
  track_id int references tracks(id) on delete set null,
  score    real not null,
  meta     jsonb not null default '{}',
  primary key (seed, mbid)
);
create index if not exists song_kin_track on song_kin(track_id) where track_id is not null;
create table if not exists song_kin_asked (
  track_id int primary key references tracks(id) on delete cascade,
  found    boolean not null,
  asked_at timestamptz not null default now()
);

-- Songs named by other services, found on YouTube Music (kin.py, 2026-12-13): what a
-- name resolves to, so a song not here yet can be offered and fetched when played.
-- `key` is folded artist|title; `video_id` null = looked for, not found.
create table if not exists yt_names (
  key      text primary key,
  video_id text,
  meta     jsonb not null default '{}',
  asked_at timestamptz not null default now()
);
alter table song_kin add column if not exists name_key text;
create index if not exists song_kin_name on song_kin(name_key) where track_id is null;
alter table artist_kin add column if not exists other_ref text;

-- How a record sounds (soundprint.py, 2026-12-13): Discogs-EffNet's 1280 numbers,
-- averaged over the record, as float16 bytes; null when it would not decode. `styles`
-- the five Discogs styles it hears most, with their scores.
create table if not exists soundprints (
  track_id int primary key references tracks(id) on delete cascade,
  model    text not null,
  print    bytea,
  styles   jsonb not null default '[]',
  made_at  timestamptz not null default now()
);

-- When a sign-in was given (it ends so long after, however often it is refreshed), and
-- why it no longer works, once a service has said so (2026-12-23).
alter table provider_accounts add column if not exists authorized_at timestamptz;
alter table provider_accounts add column if not exists broken text;

-- A long list being read in runs: what each run saw, until the last one is in and the
-- list here can be made to match it (routes_spotify._finish_liked).
create table if not exists mirror_seen (
  playlist_id int not null references playlists(id) on delete cascade,
  run         text not null,
  n           int not null,
  remote_id   text,
  track_id    int references tracks(id) on delete set null,
  title       text,
  artists     text[],
  added_at    timestamptz,
  reason      text,
  seen_at     timestamptz not null default now(),
  primary key (playlist_id, run, n)
);

-- What somebody has on a service, as it was when last asked (services.py): every list
-- with its version, whether or not it is one of this library's. `read_snapshot` is the
-- version the playlist here was read at; they differ, it is read again.
create table if not exists service_lists (
  user_id       int not null references users(id) on delete cascade,
  provider      text not null,
  remote_id     text not null,
  name          text not null,
  owner         text,
  mine          boolean not null default false,
  collaborative boolean not null default false,
  count         int,
  image         text,
  snapshot      text,
  read_snapshot text,
  pos           int not null default 0,
  gone          boolean not null default false,
  primary key (user_id, provider, remote_id)
);
create table if not exists service_albums (
  user_id      int not null references users(id) on delete cascade,
  provider     text not null,
  remote_id    text not null,
  title        text not null,
  artists      text[] not null default '{}',
  cover        text,
  release_date text,
  tracks       int,
  added_at     timestamptz,
  primary key (user_id, provider, remote_id)
);
create table if not exists service_follows (
  user_id   int not null references users(id) on delete cascade,
  provider  text not null,
  remote_id text not null,
  name      text not null,
  image     text,
  primary key (user_id, provider, remote_id)
);
create table if not exists service_state (
  user_id        int not null references users(id) on delete cascade,
  provider       text not null,
  checked_at     timestamptz,
  error          text,
  liked_total    int,
  liked_head     text,
  liked_whole_at timestamptz,
  primary key (user_id, provider)
);

-- Changing things on a service (outbox.py), only once its owner allowed it: hearts,
-- follows and playlists. Every change is a row here, before it is sent and after.
alter table service_state add column if not exists write_on boolean not null default false;
alter table service_state add column if not exists write_error text;
create table if not exists service_ops (
  id          serial primary key,
  user_id     int not null references users(id) on delete cascade,
  provider    text not null default 'spotify',
  -- like unlike | follow unfollow | add remove move rename create delete undelete
  kind        text not null,
  -- waiting | held (many at once: a person says yes first) | sent | same (it was so there
  -- already) | lacking (the service has no such song) | failed | undone
  state       text not null default 'waiting',
  playlist_id int references playlists(id) on delete set null,
  track_id    int references tracks(id) on delete set null,
  after_id    int,                                   -- move: the song it now stands under
  remote_id   text,
  name        text,
  was         text,                                  -- rename: the name before
  origin      text not null default 'here',          -- 'there': it was changed over there
  error       text,
  agreed      boolean not null default false,         -- held once, and said yes to
  made_at     timestamptz not null default now(),
  sent_at     timestamptz
);
create index if not exists service_ops_open on service_ops(user_id, state);
create index if not exists service_ops_list on service_ops(playlist_id, state);
-- A song on a service's list that the service has not got: kept through every reading.
alter table playlist_items add column if not exists only_here boolean not null default false;
-- A list made here that is also kept on a service: unlinking never takes it away.
alter table playlists add column if not exists born_here boolean not null default false;

-- Bandcamp records read for somebody's collection or wishlist: what is on each, so that
-- keeping a wishlist in step asks for the new records only (linked._bandcamp_items).
create table if not exists bandcamp_records (
  url     text primary key,
  tracks  jsonb not null,
  read_at timestamptz not null default now()
);
