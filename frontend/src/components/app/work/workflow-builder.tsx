"use client";

import { useRef, useState } from "react";
import useSWR from "swr";
import { toast } from "sonner";
import { fetcher, useMe } from "@/hooks/use-me";
import { useAppLanguage } from "@/hooks/use-app-language";
import { api, qs } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/misc";
import { LoadError, toastError } from "./states";
import { WorkflowTasks } from "./workflow-tasks";
import { LeadModal } from "./lead-modal";
import type { Member } from "@/lib/types";

const blocks = {
  email: ["E-Mail", "Email"], linkedin_connect: ["LinkedIn-Anfrage", "LinkedIn invitation"],
  linkedin_message: ["LinkedIn-Nachricht", "LinkedIn message"], call: ["Telefonanruf", "Call"],
  manual: ["Manuelle Aufgabe", "Manual task"], wait: ["Wartezeit", "Wait"], condition: ["Antwort prüfen", "Check reply"],
  lead_status: ["Leadstatus ändern", "Change lead status"], add_to_list: ["Lead einer Liste hinzufügen", "Add to list"],
  deal: ["Verkaufschance erstellen", "Create deal"], webhook: ["Webhook", "Webhook"], end: ["Kampagne beenden", "End campaign"],
};
type Kind = keyof typeof blocks;
type Reply = "positive" | "negative" | "out_of_office" | "no_reply";
const replies = { positive: ["Interesse", "Positive"], negative: ["Absage", "Negative"], out_of_office: ["Abwesend", "Out of office"], no_reply: ["Keine Antwort", "No reply"] };
type Step = { id: string; title: string; day: number; x: number; y: number; kind: Kind; subject?: string; body?: string; follow_up?: boolean; reviewer_id?: string | null; days?: number; list_id?: string; stage_id?: string | null; status?: string };
type Link = { from: string; to: string; when: Reply | null };
type Graph = { start: string; nodes: Step[]; edges: Link[] };
type Workflow = { version: number; graph: Graph; paused: boolean };
type Template = { id: string; name: string; graph: Graph };
type Named = { id: string; name: string };
type ReportFilter = { node_id?: string; outcome?: string; metric?: string; date?: string; page: number };
type EmailMetrics = {
  node: string; sent: number; delivered_estimated: number; reply_count: number;
  open_tracked: number; opened: number; click_tracked: number; clicked: number; spend_micros: number;
};
type Report = {
  population: Record<string, number>;
  counts: { node: string; kind: string; outcome: string; count: number }[];
  positions: { node: string; status: string; count: number }[];
  timeline: { date: string; node: string; outcome: string; count: number }[];
  email_metrics: EmailMetrics[];
  task_metrics: { linkedin_attempts: number; linkedin_connected: number; calls: number; calls_connected: number; appointments: number };
  sales: { currency: string; deals: number; won: number; won_cents: number }[];
  funnel: { node: string; reached: number; progressed: number }[];
  leads: { id: string; name: string; company: string; status: string; node: string }[];
  total: number;
};

const emptyGraph: Graph = { start: "", nodes: [], edges: [] };
const control = "rounded-md border bg-background px-2 py-1.5 text-sm";
const workflowWidth = 180;
const workflowHeight = 76;
const leadStatuses = ["new", "queued", "contacted", "replied", "hot", "meeting_booked", "not_interested", "do_not_contact"];

export function WorkflowBuilder({ projectId, segmentId }: { projectId: string; segmentId: string }) {
  const path = `/segments/${segmentId}/workflow`;
  const { data, error, mutate } = useSWR<Workflow | null>(path, fetcher);
  const { me } = useMe();
  const canImport = me?.role === "owner" || me?.role === "admin";
  const { data: archive } = useSWR(data === null && canImport ? `/segments/${segmentId}/outreach-history` : null, fetcher);
  if (error) return <Card className="p-4"><LoadError error={error} retry={() => void mutate()} /></Card>;
  if (data === undefined) return null;
  return <Editor key={segmentId} projectId={projectId} segmentId={segmentId} saved={data} archivedOutreach={!!archive} revalidate={() => void mutate()} />;
}

function Editor({ projectId, segmentId, saved, archivedOutreach, revalidate }: {
  projectId: string; segmentId: string; saved: Workflow | null; archivedOutreach?: boolean; revalidate: () => void;
}) {
  const path = `/segments/${segmentId}/workflow`;
  const [local, setLocal] = useState<Graph | null>(null);
  const graph = local ?? saved?.graph ?? emptyGraph;
  const { english, setEnglish, t } = useAppLanguage();
  const [selectedId, select] = useState<string | null>(null);
  const selected = graph.nodes.find((node) => node.id === selectedId);
  const [kind, setKind] = useState<Kind>("email");
  const [connection, setConnection] = useState<{ from: string; when: Reply | null } | null>(null);
  const [branch, setBranch] = useState<Reply>("no_reply");
  const [busy, setBusy] = useState(false);
  const [list, setList] = useState("");
  const [leadIds, setLeadIds] = useState("");
  const [templateName, setTemplateName] = useState("");
  const [filter, setFilter] = useState<ReportFilter>({ page: 1 });
  const drag = useRef<{ id: string; x: number; y: number; pixelX: number; pixelY: number } | null>(null);
  const { data: templates, mutate: refreshTemplates } = useSWR<Template[]>(`/projects/${projectId}/workflow-templates`, fetcher);
  const { data: lists } = useSWR<Named[]>(`/projects/${projectId}/lead-lists`, fetcher);
  const { data: stages } = useSWR<(Named & { kind: string; pipeline_id: string | null })[]>(selected?.kind === "deal" ? "/deal-stages" : null, fetcher);
  const { data: pipelines } = useSWR<Named[]>(selected?.kind === "deal" ? "/pipelines" : null, fetcher);
  const { data: members } = useSWR<Member[]>(selected?.kind === "email" ? "/organization/users" : null, fetcher);
  const { data: report, error: reportError, mutate: refreshReport } = useSWR<Report>(saved ? `${path}/report${qs(filter)}` : null, fetcher);
  const width = Math.max(760, ...graph.nodes.map(n => n.x + workflowWidth + 32));
  const height = Math.max(250, ...graph.nodes.map(n => n.y + workflowHeight + 32));

  async function run(action: () => Promise<unknown>, message: string, refresh = true) {
    setBusy(true);
    try {
      await action();
      if (refresh) { revalidate(); await refreshReport(); }
      toast.success(message);
    } catch (error) { toastError(error); }
    finally { setBusy(false); }
  }

  function updateStep(id: string, patch: Partial<Step>) {
    setLocal({ ...graph, nodes: graph.nodes.map(n => n.id === id ? { ...n, ...patch } : n) });
  }

  function add() {
    const id = crypto.randomUUID();
    const step: Step = { id, kind, title: blocks[kind][english ? 1 : 0], day: 1, x: 24 + graph.nodes.length % 3 * 230, y: 24 + Math.floor(graph.nodes.length / 3) * 112 };
    if (kind === "wait") step.days = 1;
    if (kind === "lead_status") step.status = "contacted";
    setLocal({ ...graph, start: graph.start || id, nodes: [...graph.nodes, step] });
    select(id);
  }

  function connect(from: string, to: string, when: Reply | null) {
    if (from === to || !graph.nodes.some(n => n.id === from) || !graph.nodes.some(n => n.id === to)) return;
    setLocal({ ...graph, edges: [...graph.edges.filter(e => e.from !== from || e.when !== when), { from, to, when }] });
    setConnection(null);
  }

  function remove(id: string) {
    const nodes = graph.nodes.filter(n => n.id !== id);
    setLocal({ start: graph.start === id ? nodes[0]?.id ?? "" : graph.start, nodes, edges: graph.edges.filter(e => e.from !== id && e.to !== id) });
    select(null);
    setConnection(null);
  }

  return (
    <Card className="grid gap-4 p-4">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold">{t("Kampagnen-Workflow", "Campaign workflow")}</h2>
        <Button type="button" variant="outline" size="sm" onClick={() => setEnglish(!english)}>{english ? "Deutsch" : "English"}</Button>
      </header>
      <div className="flex flex-wrap items-end gap-2">
        {archivedOutreach && !saved && !local && <Button type="button" variant="outline" loading={busy} onClick={() => void run(
          () => api(path + "/import-outreach", { method: "POST" }), t("Importierten Ablauf vorbereitet", "Imported workflow prepared")
        )}>{t("AladinOutreach-Ablauf übernehmen", "Recover AladinOutreach workflow")}</Button>}
        <label className="grid gap-1 text-sm">{t("Vorlage laden", "Load a template")}
          <select value="" className={control} onChange={event => {
            const template = templates?.find(template => template.id === event.target.value);
            if (template) { setLocal(template.graph); select(null); setConnection(null); }
          }}>
            <option value="">{t("Vorlage wählen", "Choose a template")}</option>
            {templates?.map(template => <option key={template.id} value={template.id}>{template.name}</option>)}
          </select>
        </label>
        <label className="grid gap-1 text-sm">{t("Baustein", "Step type")}
          <select className={control} value={kind} onChange={event => setKind(event.target.value as Kind)}>
            {Object.entries(blocks).map(([id, labels]) => <option key={id} value={id}>{labels[english ? 1 : 0]}</option>)}
          </select>
        </label>
        <Button type="button" variant="outline" onClick={add}>{t("Schritt hinzufügen", "Add step")}</Button>
        <Button type="button" loading={busy} disabled={!local} onClick={() => void run(
          async () => { await api(path, { method: "PUT", body: { version: saved?.version, graph } }); revalidate(); setLocal(null); },
          t("Workflow gespeichert", "Workflow saved"))}>{t("Workflow speichern", "Save workflow")}</Button>
      </div>
      <div className="max-h-[36rem] overflow-auto rounded-lg border bg-muted/40">
        <div className="relative" style={{ width, height }}>
          <svg width={width} height={height} className="pointer-events-none absolute inset-0 text-brand-500" aria-hidden>
            <defs><marker id={`workflow-arrow-${segmentId}`} markerWidth="7" markerHeight="7" refX="6" refY="3" orient="auto"><path d="M0,0 L7,3 L0,6" fill="currentColor" /></marker></defs>
            {graph.edges.map((edge) => {
              const from = graph.nodes.find(n => n.id === edge.from);
              const to = graph.nodes.find(n => n.id === edge.to);
              if (!from || !to) return null;
              const x1 = from.x + workflowWidth / 2;
              const y1 = from.y + workflowHeight;
              const x2 = to.x + workflowWidth / 2;
              const y2 = to.y;
              return <g key={`${edge.from}-${edge.when}`}>
                <path d={`M${x1} ${y1} C${x1} ${y1 + 40},${x2} ${y2 - 40},${x2} ${y2}`} stroke="currentColor" fill="none" strokeWidth="2" markerEnd={`url(#workflow-arrow-${segmentId})`} />
                {edge.when && <text x={(x1 + x2) / 2 + 5} y={(y1 + y2) / 2} fontSize="11" fill="currentColor">{replies[edge.when][english ? 1 : 0]}</text>}
              </g>;
            })}
          </svg>
          {graph.nodes.map(step => (
            <div key={step.id} className={`absolute flex h-[76px] w-[180px] flex-col overflow-hidden rounded-lg border bg-background shadow-sm ${selected?.id === step.id ? "border-brand-500" : ""}`}
              style={{ left: step.x, top: step.y }}
              onDragOver={event => event.preventDefault()}
              onDrop={event => {
                event.preventDefault();
                const from = event.dataTransfer.getData("application/x-splee-workflow");
                const node = graph.nodes.find(n => n.id === from);
                if (node) connect(from, step.id, node.kind === "condition" ? branch : null);
              }}>
              <button type="button" className="touch-none cursor-grab truncate px-2 pt-2 text-left text-sm font-medium"
                onClick={() => { if (connection) connect(connection.from, step.id, connection.when); else select(step.id); }}
                onPointerDown={(event) => {
                  if (connection) return;
                  event.currentTarget.setPointerCapture(event.pointerId);
                  drag.current = { id: step.id, x: step.x, y: step.y, pixelX: event.clientX, pixelY: event.clientY };
                }}
                onPointerMove={(event) => {
                  const active = drag.current;
                  if (!active || active.id !== step.id || !event.currentTarget.hasPointerCapture(event.pointerId)) return;
                  const dx = event.clientX - active.pixelX; const dy = event.clientY - active.pixelY;
                  if (Math.abs(dx) + Math.abs(dy) < 3) return;
                  updateStep(step.id, { x: Math.max(0, Math.min(20000, Math.round(active.x + dx))), y: Math.max(0, Math.min(20000, Math.round(active.y + dy))) });
                }}
                onPointerUp={() => { drag.current = null; }}
                onPointerCancel={() => { drag.current = null; }}>{step.title}</button>
              <span className="truncate px-2 text-xs text-muted-foreground">{t("Tag", "Day")} {step.day} · {blocks[step.kind][english ? 1 : 0]}</span>
              {step.kind !== "end" && <button type="button" draggable
                onDragStart={event => event.dataTransfer.setData("application/x-splee-workflow", step.id)}
                onClick={() => { select(step.id); setConnection({from: step.id, when: step.kind === "condition" ? branch : null}); }}
                className="mt-auto border-t px-2 text-left text-xs hover:bg-muted">{t("Verbinden", "Connect")}</button>}
            </div>
          ))}
        </div>
      </div>
      {connection && <p className="text-sm">{t("Zielschritt auswählen", "Select the destination step")}{connection.when ? ` · ${replies[connection.when][english ? 1 : 0]}` : ""} <button type="button" className="underline" onClick={() => setConnection(null)}>{t("Abbrechen", "Cancel")}</button></p>}
      {selected && (
        <section className="grid gap-2 rounded-lg border p-3 sm:grid-cols-2">
          <label className="grid gap-1 text-sm">{t("Titel", "Title")}<input className={control} maxLength={120} value={selected.title} onChange={e => updateStep(selected.id,{title:e.target.value})} /></label>
          <label className="grid gap-1 text-sm">{t("Kampagnentag", "Campaign day")}<input className={control} type="number" min={1} max={365} value={selected.day} onChange={e => updateStep(selected.id,{day:Number(e.target.value)})} /></label>
          {selected.kind === "email" && <>
            <label className="grid gap-1 text-sm">{t("Betreff", "Subject")}<input className={control} maxLength={500} value={selected.subject ?? ""} onChange={e => updateStep(selected.id,{subject:e.target.value})} /></label>
            <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={selected.follow_up ?? false} onChange={e => updateStep(selected.id,{follow_up:e.target.checked})} />{t("Antwort im vorhandenen Verlauf", "Reply in the existing thread")}</label>
            <label className="grid gap-1 text-sm">{t("Freigabe durch", "Approved by")}<select className={control} value={selected.reviewer_id ?? ""} onChange={e => updateStep(selected.id, { reviewer_id: e.target.value || null })}>
              <option value="">{t("Beliebiges Teammitglied", "Any team member")}</option>
              {members?.map(member => <option key={member.user_id} value={member.user_id}>{member.name || member.email}</option>)}
            </select></label>
          </>}
          {["email","linkedin_connect","linkedin_message","call","manual"].includes(selected.kind) && <label className="grid gap-1 text-sm sm:col-span-2">{t("Text und Anleitung", "Message and instructions")}<textarea className={control} rows={3} value={selected.body ?? ""} onChange={e => updateStep(selected.id,{body:e.target.value})} /></label>}
          {selected.kind === "wait" && <label className="grid gap-1 text-sm">{t("Wartetage", "Days to wait")}<input className={control} type="number" min={1} max={365} value={selected.days ?? 1} onChange={e => updateStep(selected.id,{days:Number(e.target.value)})} /></label>}
          {selected.kind === "lead_status" && <label className="grid gap-1 text-sm">{t("Zielstatus", "Target status")}<select className={control} value={selected.status} onChange={e => updateStep(selected.id,{status:e.target.value})}>{leadStatuses.map(s => <option key={s}>{s}</option>)}</select></label>}
          {selected.kind === "add_to_list" && <label className="grid gap-1 text-sm">{t("Leadliste", "Lead list")}<select className={control} value={selected.list_id ?? ""} onChange={e => updateStep(selected.id,{list_id:e.target.value})}>
            <option value="">{t("Wählen", "Choose")}</option>{lists?.map(l => <option key={l.id} value={l.id}>{l.name}</option>)}</select></label>}
          {selected.kind === "deal" && <label className="grid gap-1 text-sm">{t("Deal-Station", "Deal stage")}<select className={control} value={selected.stage_id ?? ""} onChange={e => updateStep(selected.id,{stage_id:e.target.value || null})}>
            <option value="">{t("Standardstation", "Default stage")}</option>{stages?.filter(s => s.kind === "open").map(s => {
              const pipeline = s.pipeline_id ? pipelines?.find(p => p.id === s.pipeline_id)?.name : t("Standardpipeline", "Default pipeline");
              return <option key={s.id} value={s.id}>{[pipeline, s.name].filter(Boolean).join(" · ")}</option>;
            })}</select></label>}
          {selected.kind === "condition" && <label className="grid gap-1 text-sm">{t("Zu verbindender Ausgang", "Branch to connect")}<select className={control} value={branch} onChange={e => {setBranch(e.target.value as Reply); if (connection?.from===selected.id) setConnection({from:selected.id,when:e.target.value as Reply});}}>
            {Object.entries(replies).map(([key,v])=><option key={key} value={key}>{v[english?1:0]}</option>)}</select></label>}
          <div className="flex flex-wrap gap-2 sm:col-span-2">
            <Button type="button" size="sm" variant="outline" onClick={() => setLocal({...graph,start:selected.id})} disabled={graph.start===selected.id}>{t("Als Start setzen","Set as first")}</Button>
            <Button type="button" size="sm" variant="outline" onClick={() => remove(selected.id)}>{t("Schritt entfernen","Remove step")}</Button>
            {graph.edges.filter(e=>e.from===selected.id).map(edge => <Button key={edge.when ?? "next"} size="sm" type="button" variant="ghost" onClick={()=>setLocal({...graph,edges:graph.edges.filter(e=>e!==edge)})}>
              {t("Verbindung lösen","Disconnect")} · {edge.when ? replies[edge.when][english?1:0] : graph.nodes.find(n=>n.id===edge.to)?.title}</Button>)}
          </div>
        </section>
      )}
      <div className="flex flex-wrap items-end gap-2">
        <label className="grid gap-1 text-sm">{t("Vorlagenname", "Template name")}<input className={control} value={templateName} maxLength={120} onChange={e => setTemplateName(e.target.value)} /></label>
        <Button type="button" variant="outline" disabled={!templateName.trim() || busy} onClick={() => void run(async () => {
          await api(`/projects/${projectId}/workflow-templates`, {body:{name:templateName,graph}});
          setTemplateName(""); await refreshTemplates();
        }, t("Vorlage gespeichert", "Template saved"), false)}>{t("Als Vorlage speichern", "Save as template")}</Button>
      </div>
      {saved && <section className="grid gap-3 border-t pt-3">
        <p className="text-sm">{saved.paused ? t("Pausiert","Paused") : t("Aktiv","Active")} · {t("Version","Version")} {saved.version}</p>
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant="outline" disabled={busy || !!local} onClick={() => void run(() => api(path + "/status",{body:{paused:!saved.paused}}), t("Status gespeichert","Status saved"))}>{saved.paused ? t("Fortsetzen","Resume") : t("Pausieren","Pause")}</Button>
          <Button type="button" variant="outline" disabled={busy || saved.paused} onClick={() => void run(async () => {
            const result=await api<{processed:number}>(path + "/run-due", {method:"POST"});
            toast.info(t(`${result.processed} fällige Schritte verarbeitet`,`Processed ${result.processed} due steps`));
          },t("Aufgaben aktualisiert","Tasks updated"))}>{t("Fällige Schritte bearbeiten","Process due steps")}</Button>
        </div>
        <form className="flex flex-wrap items-end gap-2" onSubmit={event => {
          event.preventDefault(); void run(async () => {
            const ids=leadIds.split(/[\s,]+/).filter(Boolean);
            const result=await api<{added:number}>(path + "/enroll",{body:list?{list_id:list}:{leads:ids}});
            toast.info(t(`${result.added} Leads aufgenommen`,`${result.added} leads enrolled`)); setLeadIds("");
          },t("Teilnahme gespeichert","Enrollment saved"));
        }}>
          <label className="grid gap-1 text-sm">{t("Liste aufnehmen","Enroll a list")}<select className={control} value={list} onChange={e=>setList(e.target.value)}><option value="">{t("Lead-IDs eingeben","Enter lead IDs")}</option>{lists?.map(l=><option key={l.id} value={l.id}>{l.name}</option>)}</select></label>
          {!list && <label className="grid gap-1 text-sm">{t("Lead-IDs","Lead IDs")}<input className={control} value={leadIds} onChange={e=>setLeadIds(e.target.value)} /></label>}
          <Button type="submit" disabled={busy || !!local || !(list || leadIds.trim())}>{t("Aufnehmen","Enroll")}</Button>
        </form>
        <WorkflowTasks segmentId={segmentId} onComplete={() => void refreshReport()} />
        {reportError && <LoadError error={reportError} retry={() => void refreshReport()} />}
        {report && <ReportView projectId={projectId} report={report} graph={saved.graph} filter={filter} setFilter={setFilter} english={english} />}
      </section>}
    </Card>
  );
}

type Comparison = { id: string; name: string; leads: number; finished: number; positive: number; deals: number };

function ReportView({ projectId, report, graph, filter, setFilter, english }: {
  projectId: string; report: Report; graph: Graph; filter: ReportFilter;
  setFilter: (filter: ReportFilter) => void; english: boolean;
}) {
  const [lead, setLead] = useState<string | null>(null);
  const { data: comparison } = useSWR<Comparison[]>(`/projects/${projectId}/workflow-comparison`, fetcher);
  const t = (de: string, en: string) => english ? en : de;
  const locale = english ? "en-GB" : "de-DE";
  const title = (id: string) => graph.nodes.find(n => n.id === id)?.title ?? id;
  const rate = (n: number, d: number) => d ? new Intl.NumberFormat(locale, { style: "percent", maximumFractionDigits: 1 }).format(n / d) : "–";
  const money = (n: number, currency: string) => new Intl.NumberFormat(locale, { style: "currency", currency }).format(n);
  const totals = (key: keyof Omit<EmailMetrics, "node">) => report.email_metrics.reduce((sum, row) => sum + row[key], 0);
  const tasks = report.task_metrics;
  const population = report.population;
  const spend = totals("spend_micros") / 1e6;
  const sales = report.sales;
  const cards: [string, string, string | number][] = [
    ["leads", "Leads", population.leads], ["active", t("Aktiv", "Active"), population.active],
    ["finished", t("Abgeschlossen", "Finished"), population.finished], ["stopped", t("Gestoppt", "Stopped"), population.stopped],
    ["sent", t("E-Mails versandt", "Emails sent"), totals("sent")],
    ["delivered", t("Zugestellt (geschätzt)", "Delivered (estimated)"), totals("delivered_estimated")],
    ["opened", t("Öffnungsrate", "Open rate"), rate(totals("opened"), totals("open_tracked"))],
    ["clicked", t("Klickrate", "Click rate"), rate(totals("clicked"), totals("click_tracked"))],
    ["replied", t("Antwortrate", "Reply rate"), rate(totals("reply_count"), totals("sent"))],
    ["positive", t("Positive Antworten", "Positive replies"), population.positive],
    ["negative", t("Absagen", "Negative replies"), population.negative],
    ["linkedin_connected", t("LinkedIn-Vernetzungsquote", "LinkedIn connection rate"), rate(tasks.linkedin_connected, tasks.linkedin_attempts)],
    ["calls", t("Anrufe", "Calls"), tasks.calls],
    ["calls_connected", t("Telefonisch erreicht", "Reached by phone"), rate(tasks.calls_connected, tasks.calls)],
    ["appointments", t("Termine", "Appointments"), tasks.appointments],
    ["deals", t("Verkaufschancen", "Deals"), sales.reduce((sum, row) => sum + row.deals, 0)],
    ["won", t("Gewonnene Aufträge", "Won deals"), sales.reduce((sum, row) => sum + row.won, 0)],
    ["won", t("Umsatz", "Revenue"), sales.map(row => money(row.won_cents / 100, row.currency)).join(" + ") || "–"],
    ["leads", t("E-Mail-Kosten je Lead", "Email cost per lead"), population.leads ? money(spend / population.leads, "USD") : "–"],
    ["appointments", t("E-Mail-Kosten je Termin", "Email cost per appointment"), tasks.appointments ? money(spend / tasks.appointments, "USD") : "–"],
  ];
  const activity = new Map<string, number>();
  for (const row of report.timeline) activity.set(row.date, (activity.get(row.date) ?? 0) + row.count);
  const days = [...activity].slice(-30);
  const maximum = Math.max(1, ...days.map(([, count]) => count));
  const picked = Boolean(filter.node_id || filter.outcome || filter.metric || filter.date);
  return (
    <section className="grid gap-3">
      <h3 className="font-semibold">{t("Workflow-Analytics", "Workflow analytics")}</h3>
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 2xl:grid-cols-5">
        {cards.map(([metric, label, value]) => <button key={label} type="button" onClick={() => setFilter({ metric, page: 1 })}
          className="rounded-md border p-2 text-left text-sm hover:bg-muted"><span>{label}</span><strong className="block text-lg tabular-nums">{value}</strong></button>)}
      </div>
      {days.length > 0 && <div>
        <h4 className="text-sm font-medium">{t("Schrittaktivität im Zeitverlauf", "Step activity over time")}</h4>
        <div className="flex h-24 items-end gap-1 overflow-x-auto border-b p-1">
          {days.map(([date, count]) => <button key={date} type="button" title={`${date} · ${count}`} aria-label={`${date} · ${count}`}
            onClick={() => setFilter({ date, page: 1 })} className="min-w-3 flex-1 rounded-t bg-brand-500/75 hover:bg-brand-500"
            style={{ height: `${count / maximum * 100}%` }} />)}
        </div>
        <div className="flex justify-between text-xs text-muted-foreground"><span>{days[0]?.[0]}</span><span>{days.at(-1)?.[0]}</span></div>
      </div>}
      <details className="rounded border p-2" open>
        <summary className="cursor-pointer text-sm font-medium">{t("Funnel und Schrittkennzahlen", "Funnel and step metrics")}</summary>
        {report.funnel.slice().sort((a, b) => (graph.nodes.find(n => n.id === a.node)?.day ?? 0) - (graph.nodes.find(n => n.id === b.node)?.day ?? 0)).map(row => {
          const current = report.positions.filter(p => p.node === row.node).reduce((sum, p) => sum + p.count, 0);
          const emails = report.email_metrics.find(m => m.node === row.node);
          return <div key={row.node} className="grid gap-1 border-b py-2 text-sm last:border-0">
            <button type="button" onClick={() => setFilter({ node_id: row.node, page: 1 })} className="flex items-center justify-between gap-2 text-left hover:underline">
              <span>{title(row.node)}</span><span>{row.reached} · {rate(row.progressed, row.reached)}</span>
            </button>
            <div className="h-1 rounded bg-muted"><div className="h-full rounded bg-brand-500" style={{ width: `${row.reached / Math.max(1, population.leads) * 100}%` }} /></div>
            <div className="flex flex-wrap gap-1">
              <Button size="sm" variant="ghost" onClick={() => setFilter({ node_id: row.node, metric: "position", page: 1 })}>{t("Hier zugeordnet", "At this step")} · {current}</Button>
              {emails && cards.filter(([metric]) => ["sent", "delivered", "opened", "clicked", "replied"].includes(metric)).map(([metric, label]) => {
                const results = { sent: emails.sent, delivered: emails.delivered_estimated, opened: rate(emails.opened, emails.open_tracked),
                  clicked: rate(emails.clicked, emails.click_tracked), replied: rate(emails.reply_count, emails.sent) };
                return <Button size="sm" variant="ghost" key={metric} onClick={() => setFilter({ node_id: row.node, metric, page: 1 })}>
                  {label} · {results[metric as keyof typeof results]}
                </Button>;
              })}
              {report.counts.filter(c => c.node === row.node).map(c => <Button variant="outline" size="sm" key={c.outcome}
                onClick={() => setFilter({ node_id: c.node, outcome: c.outcome, page: 1 })}>{c.outcome} · {c.count}</Button>)}
            </div>
          </div>;
        })}
      </details>
      {!!comparison?.length && <details className="rounded border p-2">
        <summary className="cursor-pointer text-sm font-medium">{t("Kampagnenvergleich", "Campaign comparison")}</summary>
        <div className="overflow-x-auto"><table className="w-full text-left text-sm">
          <thead><tr>{[t("Kampagne", "Campaign"), "Leads", t("Abschlussrate", "Completion rate"), t("Positive Antworten", "Positive replies"), t("Verkaufschancen", "Deals")]
            .map(label => <th className="p-2 font-medium" key={label}>{label}</th>)}</tr></thead>
          <tbody>{comparison.map(row => <tr key={row.id} className="border-t">
            {[row.name, row.leads, rate(row.finished, row.leads), row.positive, row.deals].map((value, i) => <td key={i} className="p-2">{value}</td>)}
          </tr>)}</tbody>
        </table></div>
      </details>}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 className="text-sm font-medium">{t("Zugehörige Leads", "Matching leads")} · {report.total}</h4>
        {picked && <Button variant="ghost" size="sm" onClick={() => setFilter({ page: 1 })}>{t("Alle Leads", "All leads")}</Button>}
      </div>
      <ul className="grid grid-cols-1 gap-1 text-sm sm:grid-cols-2">{report.leads.map(l => <li key={l.id}>
        <button type="button" onClick={() => setLead(l.id)} className="text-left hover:underline">{l.name || l.company} · {title(l.node)}</button>
      </li>)}</ul>
      {lead && <LeadModal leadId={lead} onClose={() => setLead(null)} />}
      {report.total>50 && <div className="flex gap-2">
        <Button variant="outline" size="sm" disabled={filter.page===1} onClick={()=>setFilter({...filter,page:filter.page-1})}>{t("Zurück","Previous")}</Button>
        <Button variant="outline" size="sm" disabled={filter.page*50>=report.total} onClick={()=>setFilter({...filter,page:filter.page+1})}>{t("Weiter","Next")}</Button>
      </div>}
    </section>
  );
}
