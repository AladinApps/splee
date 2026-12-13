-- Imported lists overlap. Their members can also have a separate, native campaign.
create table outreach_list_companies (
    segment_id uuid not null references segments(id) on delete cascade,
    company_id uuid not null references companies(id) on delete cascade,
    primary key (segment_id, company_id)
);

create table outreach_list_leads (
    segment_id uuid not null references segments(id) on delete cascade,
    lead_id uuid not null references leads(id) on delete cascade,
    primary key (segment_id, lead_id)
);

create index outreach_list_companies_by_company on outreach_list_companies (company_id);
create index outreach_list_leads_by_lead on outreach_list_leads (lead_id);

alter table outreach_list_companies enable row level security;
alter table outreach_list_leads enable row level security;

insert into outreach_list_leads (segment_id, lead_id)
select s.id, l.id
from segments s
join leads l on l.project_id = s.project_id
where s.imported_from = 'aladinoutreach'
  and s.imported_id like 'list:%'
  and l.personalization->'lists' ? substring(s.imported_id from 6)
on conflict do nothing;
