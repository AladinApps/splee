"use client";

import { useSyncExternalStore } from "react";

const storageKey = "splee:app-language";
const languageChange = "splee:language-change";
const serverLanguage = () => "de" as const;
const storedLanguage = () => localStorage.getItem(storageKey) === "en" ? "en" as const : "de" as const;

function subscribe(onChange: () => void) {
  const onStorage = (event: StorageEvent) => {
    if (event.key === storageKey || event.key === null) onChange();
  };
  window.addEventListener("storage", onStorage);
  window.addEventListener(languageChange, onChange);
  return () => {
    window.removeEventListener("storage", onStorage);
    window.removeEventListener(languageChange, onChange);
  };
}

function setEnglish(english: boolean) {
  localStorage.setItem(storageKey, english ? "en" : "de");
  window.dispatchEvent(new Event(languageChange));
}

const german: Record<string, string> = {
  Overview:"Übersicht", Analytics:"Auswertung", Campaigns:"Kampagnen", Companies:"Unternehmen",
  Emails:"E-Mails", Inbox:"Posteingang", Texts:"SMS", Calls:"Anrufe", Feedback:"Rückmeldungen",
  Playbook:"Vertriebsleitfaden", Questionnaires:"Fragebögen", "Agent runs":"Agentenläufe",
  "Agent settings":"Agenten-Einstellungen", Targeting:"Zielgruppen", Competitors:"Wettbewerber",
  "Daily limit":"Tageslimit", Schedule:"Versandzeiten", "Email templates":"E-Mail-Vorlagen",
  "Follow-ups":"Folgeschritte", "Auto-replies":"Automatische Antworten", Assignment:"Zuweisung",
  "Saved replies":"Gespeicherte Antworten", Materials:"Dokumente", Channels:"Kanäle", Integrations:"Integrationen",
  Mailboxes:"Postfächer", Deliverability:"Zustellbarkeit", "Booking pages":"Terminbuchung",
  "Do-not-contact":"Sperrliste", "Hidden companies":"Ausgeblendete Unternehmen", Notifications:"Benachrichtigungen",
  "API keys":"API-Schlüssel", "Data export":"Datenexport", "Audit log":"Änderungsprotokoll", Account:"Konto",
  "All projects":"Alle Projekte", Today:"Heute", Pipeline:"Vertriebspipeline", Customers:"Kunden",
  "New project":"Neues Projekt", "New campaign":"Neue Kampagne", "API docs":"API-Dokumentation",
  "Source code":"Quellcode", "Sign out":"Abmelden", "Open menu":"Menü öffnen", "Close menu":"Menü schließen",
  "Skip to content":"Zum Inhalt springen", "No project":"Kein Projekt",
};

export function useAppLanguage() {
  const language = useSyncExternalStore(subscribe, storedLanguage, serverLanguage);
  const english = language === "en";
  return { language, english, setEnglish,
    t: (de: string, en: string) => english ? en : de,
    label: (name: string) => english ? name : german[name] ?? name,
  };
}
