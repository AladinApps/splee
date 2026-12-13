create table deal_pipelines (
    id uuid primary key default gen_random_uuid(),
    org_id uuid not null references organizations(id) on delete cascade,
    name text not null,
    created_at timestamptz not null default now()
);
create unique index deal_pipelines_name on deal_pipelines(org_id, lower(name));
alter table deal_stages add column pipeline_id uuid references deal_pipelines(id);
create index deal_stages_pipeline on deal_stages(org_id, pipeline_id, position);
alter table deal_pipelines enable row level security;

create table deal_activity (
    id bigint generated always as identity primary key,
    deal_id uuid not null references deals(id) on delete cascade,
    kind text not null,
    detail jsonb not null,
    at timestamptz not null default now()
);
create index deal_activity_recent on deal_activity (deal_id, at desc, id desc);
alter table deal_activity enable row level security;

create function record_deal_activity() returns trigger
language plpgsql set search_path from current as $$
begin
    if TG_OP = 'INSERT' then
        insert into deal_activity(deal_id,kind,detail)
          values(new.id,'created',jsonb_build_object('stage_id',new.stage_id,'status',new.status,'value_cents',new.value_cents));
    else
        if new.stage_id is distinct from old.stage_id then
            insert into deal_activity(deal_id,kind,detail)
              values(new.id,'stage_changed',jsonb_build_object('from',old.stage_id,'to',new.stage_id,'status',new.status));
        end if;
        if row(new.value_cents,new.currency,new.close_date,new.owner_id,new.notes)
            is distinct from row(old.value_cents,old.currency,old.close_date,old.owner_id,old.notes) then
            insert into deal_activity(deal_id,kind,detail)
              values(new.id,'updated',jsonb_build_object('value_cents',new.value_cents,'currency',new.currency,'close_date',new.close_date,
                                                       'owner_id',new.owner_id,'notes_changed',new.notes is distinct from old.notes));
        end if;
    end if;
    return new;
end $$;

create trigger deals_activity after insert or update on deals for each row execute function record_deal_activity();
