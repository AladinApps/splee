create table crm_lead_lists (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id) on delete cascade,
    name text not null,
    description text not null default '',
    created_at timestamptz not null default now()
);
create unique index crm_lead_lists_name on crm_lead_lists(project_id, lower(name));
create table crm_lead_list_members (
    list_id uuid not null references crm_lead_lists(id) on delete cascade,
    lead_id uuid not null references leads(id) on delete cascade,
    added_at timestamptz not null default now(),
    primary key (list_id, lead_id)
);
create index crm_lead_lists_by_lead on crm_lead_list_members(lead_id);

insert into crm_lead_lists (id, project_id, name, description, created_at)
select id, project_id, case when number=1 then name else name || ' · ' || id::text end, description, created_at
from (
    select id, project_id, name, description, created_at,
           row_number() over(partition by project_id,lower(name) order by created_at,id) as number
    from segments where imported_from = 'aladinoutreach' and imported_id like 'list:%'
) lists;
insert into crm_lead_list_members (list_id, lead_id)
select m.segment_id, m.lead_id
from outreach_list_leads m join crm_lead_lists l on l.id = m.segment_id
on conflict do nothing;

create table crm_lead_profiles (
    lead_id uuid primary key references leads(id) on delete cascade,
    tags text[] not null default '{}',
    fields jsonb not null default '{}',
    contact_channels jsonb not null default '{}',
    updated_at timestamptz not null default now()
);
create index crm_lead_profiles_tags on crm_lead_profiles using gin(tags);

create table campaign_workflow_templates (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id) on delete cascade,
    name text not null,
    graph jsonb not null,
    created_at timestamptz not null default now()
);
create table campaign_workflows (
    id uuid primary key default gen_random_uuid(),
    segment_id uuid not null unique references segments(id) on delete cascade,
    graph jsonb not null,
    version integer not null default 1,
    paused boolean not null default true,
    updated_at timestamptz not null default now()
);
create table campaign_workflow_enrollments (
    id uuid primary key default gen_random_uuid(),
    workflow_id uuid not null references campaign_workflows(id) on delete cascade,
    lead_id uuid not null references leads(id) on delete cascade,
    graph jsonb not null,
    version integer not null,
    node_id text not null,
    status text not null check (status in ('running', 'waiting_for_task', 'waiting_for_email', 'finished', 'stopped')),
    due_at timestamptz not null,
    reply text,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    unique (workflow_id, lead_id)
);
create index campaign_workflow_enrollments_due on campaign_workflow_enrollments (workflow_id, due_at, id);
create unique index campaign_workflow_enrollments_active_lead on campaign_workflow_enrollments (lead_id)
where status in ('running', 'waiting_for_task', 'waiting_for_email');

create table campaign_workflow_events (
    id uuid primary key default gen_random_uuid(),
    enrollment_id uuid not null references campaign_workflow_enrollments(id) on delete cascade,
    node_id text not null,
    kind text not null,
    outcome text not null,
    email_id uuid references email_messages(id) on delete set null,
    detail jsonb not null default '{}',
    created_at timestamptz not null default now()
);
create index campaign_workflow_events_enrollment on campaign_workflow_events(enrollment_id, created_at);
create table campaign_workflow_tasks (
    id uuid primary key default gen_random_uuid(),
    enrollment_id uuid not null references campaign_workflow_enrollments(id) on delete cascade,
    node_id text not null,
    kind text not null check (kind in ('linkedin_connect', 'linkedin_message', 'call', 'manual')),
    title text not null,
    body text not null default '',
    due_at timestamptz not null,
    completed_at timestamptz,
    completed_by uuid references users(id) on delete set null,
    outcome text,
    note text not null default '',
    unique (enrollment_id, node_id)
);
create index campaign_workflow_tasks_due on campaign_workflow_tasks(due_at) where completed_at is null;
alter table email_messages add column workflow_enrollment_id uuid references campaign_workflow_enrollments(id) on delete set null;
alter table email_messages add column workflow_reviewer_id uuid;

create function cancel_workflow_drafts_before_delete() returns trigger
language plpgsql set search_path from current as $$
begin
    update email_messages set status='cancelled',error='Workflow enrollment removed'
    where workflow_enrollment_id=old.id and status in ('draft','approved','scheduled');
    return old;
end $$;
create trigger workflow_enrollment_drop before delete on campaign_workflow_enrollments
for each row execute function cancel_workflow_drafts_before_delete();

alter table crm_lead_lists enable row level security;
alter table crm_lead_list_members enable row level security;
alter table crm_lead_profiles enable row level security;
alter table campaign_workflow_templates enable row level security;
alter table campaign_workflows enable row level security;
alter table campaign_workflow_enrollments enable row level security;
alter table campaign_workflow_events enable row level security;
alter table campaign_workflow_tasks enable row level security;
