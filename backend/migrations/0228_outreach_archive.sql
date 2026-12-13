alter table sessions add column supabase_access_token text;

create table outreach_campaign_history (
    segment_id uuid primary key references segments(id) on delete cascade,
    source_id text not null,
    history jsonb not null
);

create table outreach_source_records (
    project_id uuid not null references projects(id) on delete cascade,
    kind text not null check (kind in ('lead', 'linkedin', 'list')),
    source_id text not null,
    record jsonb not null,
    primary key (project_id, kind, source_id)
);

create table outreach_campaign_documents (
    id uuid primary key,
    segment_id uuid not null references outreach_campaign_history(segment_id) on delete cascade,
    material_id uuid not null,
    phase_id text,
    filename text not null,
    storage_path text not null unique,
    sha256 text not null,
    size_bytes bigint not null check (size_bytes > 0)
);

create index outreach_campaign_documents_segment on outreach_campaign_documents(segment_id);

create table outreach_campaign_results (
    id uuid primary key default gen_random_uuid(),
    segment_id uuid not null references outreach_campaign_history(segment_id) on delete cascade,
    phase_id text,
    author_id uuid not null references users(id),
    result text not null check (result in ('note', 'reply', 'interested', 'declined', 'appointment')),
    note text not null check (length(note) between 1 and 2000),
    created_at timestamptz not null default now()
);

create index outreach_campaign_results_segment on outreach_campaign_results(segment_id, created_at desc);

-- The four tables use the server-only role for access. Deny direct access via Supabase PostgREST.
alter table outreach_campaign_history enable row level security;
alter table outreach_source_records enable row level security;
alter table outreach_campaign_documents enable row level security;
alter table outreach_campaign_results enable row level security;
