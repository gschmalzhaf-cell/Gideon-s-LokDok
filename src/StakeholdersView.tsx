import { useEffect, useMemo, useState } from "preact/hooks";
import { formatAmountCents, formatDocDate, formatIban } from "./format";
import {
  BuildingIcon,
  CalendarIcon,
  CheckIcon,
  CopyIcon,
  CreditCardIcon,
  EyeIcon,
  FolderIcon,
  HashIcon,
  SearchIcon,
  SparklesIcon,
  TagIcon,
  UserIcon,
  UsersIcon,
  XIcon,
} from "./icons";
import type { StakeholderProfile } from "./types";

type RoleFilter = "alle" | "sender" | "recipient";

type StakeholdersViewProps = {
  stakeholders: StakeholderProfile[];
  initialSelectedId: string | null;
  onClearInitialSelected: () => void;
  onOpenViewer: (docName: string) => void;
  onOpenDocumentInLibrary: (docName: string) => void;
  onFilterLibraryByStakeholder: (stakeholder: StakeholderProfile) => void;
  onCopyText: (text: string, label?: string) => void;
  onOpenAiTab: () => void;
};

function isSenderRole(roles: string[]): boolean {
  return roles.some((r) => /absender|firma/i.test(r));
}

function isRecipientRole(roles: string[]): boolean {
  return roles.some((r) => /adressat|empf/i.test(r));
}

export function StakeholdersView({
  stakeholders,
  initialSelectedId,
  onClearInitialSelected,
  onOpenViewer,
  onOpenDocumentInLibrary,
  onFilterLibraryByStakeholder,
  onCopyText,
  onOpenAiTab,
}: StakeholdersViewProps) {
  const [search, setSearch] = useState("");
  const [roleFilter, setRoleFilter] = useState<RoleFilter>("alle");
  const [selectedId, setSelectedId] = useState<string | null>(
    initialSelectedId ?? stakeholders[0]?.id ?? null
  );
  const [copiedIban, setCopiedIban] = useState<string | null>(null);

  // Sync external navigation jump (e.g. clicking Firma/Adressat pill in Inspector)
  useEffect(() => {
    if (!initialSelectedId) return;
    const targetLower = initialSelectedId.toLowerCase();
    const match = stakeholders.find(
      (s) =>
        s.id.toLowerCase() === targetLower ||
        s.name.toLowerCase() === targetLower
    );
    if (match) {
      setSearch("");
      setRoleFilter("alle");
      setSelectedId(match.id);
    }
    onClearInitialSelected();
  }, [initialSelectedId, stakeholders, onClearInitialSelected]);

  const roleCounts = useMemo(() => {
    let sender = 0;
    let recipient = 0;
    for (const s of stakeholders) {
      if (isSenderRole(s.roles)) sender++;
      if (isRecipientRole(s.roles)) recipient++;
    }
    return { alle: stakeholders.length, sender, recipient };
  }, [stakeholders]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return stakeholders.filter((s) => {
      if (roleFilter === "sender" && !isSenderRole(s.roles)) return false;
      if (roleFilter === "recipient" && !isRecipientRole(s.roles)) return false;
      if (!q) return true;
      return (
        s.name.toLowerCase().includes(q) ||
        s.summary.toLowerCase().includes(q) ||
        s.ibans.some((i) => i.replace(/\s+/g, "").toLowerCase().includes(q.replace(/\s+/g, ""))) ||
        s.order_refs.some((r) => r.toLowerCase().includes(q)) ||
        s.invoice_refs.some((r) => r.toLowerCase().includes(q)) ||
        s.topics.some((t) => t.toLowerCase().includes(q)) ||
        s.doc_types.some((t) => t.toLowerCase().includes(q)) ||
        s.documents.some((d) => d.name.toLowerCase().includes(q))
      );
    });
  }, [stakeholders, search, roleFilter]);

  const selected = useMemo(() => {
    if (!filtered.length) return null;
    return filtered.find((s) => s.id === selectedId) ?? filtered[0];
  }, [filtered, selectedId]);

  const handleCopyIban = (iban: string) => {
    const formatted = formatIban(iban);
    onCopyText(formatted, `IBAN ${formatted} kopiert.`);
    setCopiedIban(iban);
    window.setTimeout(() => {
      setCopiedIban((curr) => (curr === iban ? null : curr));
    }, 1800);
  };

  if (stakeholders.length === 0) {
    return (
      <div class="center-state">
        <div class="dropzone-empty">
          <div class="dropzone-icon">
            <UsersIcon size={24} />
          </div>
          <h2>Noch keine Stakeholder-Profile vorhanden</h2>
          <p>
            Sobald Dokumente über Mistral KI analysiert oder im Detail-Inspektor mit
            Firma / Absender oder Adressat versehen werden, bündelt LokDok hier automatisch
            alle Kontodaten, Aufträge, Beträge und Inhalte pro Kontakt.
          </p>
          <div class="empty-actions">
            <button type="button" class="btn btn-primary" onClick={onOpenAiTab}>
              <SparklesIcon size={15} />
              <span>Mistral KI öffnen</span>
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div class="stakeholders-workspace" id="stakeholders-view">
      {/* Left pane: searchable & role-filtered list */}
      <section class="stakeholders-list-pane" aria-label="Stakeholder-Liste">
        <div class="stakeholders-list-head">
          <div class="stakeholders-list-title">
            <h1>Stakeholder</h1>
            <span class="nav-badge">{filtered.length}</span>
          </div>

          <div class="search-box" style={{ minWidth: "0" }}>
            <span class="search-icon">
              <SearchIcon size={15} />
            </span>
            <input
              id="input-stakeholder-search"
              type="text"
              class="search-input"
              style={{ paddingRight: search ? "34px" : "12px", paddingTop: "7px", paddingBottom: "7px" }}
              value={search}
              onInput={(e) => setSearch(e.currentTarget.value)}
              placeholder="Name, IBAN, Auftrag, Thema…"
              aria-label="Stakeholder durchsuchen"
            />
            {search && (
              <button
                type="button"
                class="search-clear"
                onClick={() => setSearch("")}
                title="Suche leeren"
                aria-label="Stakeholder-Suche leeren"
              >
                <XIcon size={13} />
              </button>
            )}
          </div>

          <div class="segmented" role="tablist" aria-label="Rolle filtern">
            {(
              [
                ["alle", "Alle", roleCounts.alle],
                ["sender", "Firmen", roleCounts.sender],
                ["recipient", "Adressaten", roleCounts.recipient],
              ] as const
            ).map(([val, label, count]) => (
              <button
                key={val}
                type="button"
                role="tab"
                aria-selected={roleFilter === val}
                class={`segmented-btn ${roleFilter === val ? "active" : ""}`}
                onClick={() => setRoleFilter(val)}
              >
                <span>{label}</span>
                <span class="segmented-count">{count}</span>
              </button>
            ))}
          </div>
        </div>

        <div class="stakeholders-list-scroll">
          {filtered.length === 0 ? (
            <div class="ocr-empty-box">
              <strong>Keine Treffer</strong>
              Kein Stakeholder passt zum Suchbegriff oder Rollenfilter.
            </div>
          ) : (
            filtered.map((s) => {
              const isSelected = selected?.id === s.id;
              const sender = isSenderRole(s.roles);
              return (
                <button
                  key={s.id}
                  type="button"
                  class={`stakeholder-card ${isSelected ? "selected" : ""}`}
                  onClick={() => setSelectedId(s.id)}
                >
                  <div class={`stakeholder-avatar ${sender ? "" : "recipient"}`}>
                    {sender ? <BuildingIcon size={18} /> : <UserIcon size={18} />}
                  </div>
                  <div class="stakeholder-card-body">
                    <div class="stakeholder-card-name" title={s.name}>
                      {s.name}
                    </div>
                    <div class="stakeholder-card-roles">
                      {s.roles.map((role) => (
                        <span key={role} class="status-pill muted">
                          {role}
                        </span>
                      ))}
                    </div>
                    <div class="stakeholder-card-foot">
                      <span>
                        {s.document_count}{" "}
                        {s.document_count === 1 ? "Dokument" : "Dokumente"}
                      </span>
                      {s.total_amount_cents > 0 && (
                        <span class="stakeholder-card-amount">
                          {formatAmountCents(s.total_amount_cents, s.currency)}
                        </span>
                      )}
                    </div>
                  </div>
                </button>
              );
            })
          )}
        </div>
      </section>

      {/* Right pane: detailed Stakeholder profile */}
      <section class="stakeholders-detail-pane" aria-label="Stakeholder-Profil">
        {selected ? (
          <div class="stakeholder-detail-inner">
            {/* Hero Header */}
            <header class="stakeholder-hero">
              <div class="stakeholder-hero-left">
                <div
                  class={`stakeholder-avatar lg ${
                    isSenderRole(selected.roles) ? "" : "recipient"
                  }`}
                >
                  {isSenderRole(selected.roles) ? (
                    <BuildingIcon size={24} />
                  ) : (
                    <UserIcon size={24} />
                  )}
                </div>
                <div style={{ minWidth: 0 }}>
                  <h2 id="stakeholder-detail-name">{selected.name}</h2>
                  <div class="stakeholder-hero-meta">
                    {selected.roles.map((role) => (
                      <span key={role} class="status-pill ok">
                        {role}
                      </span>
                    ))}
                    <span class="status-pill muted">
                      {selected.document_count}{" "}
                      {selected.document_count === 1 ? "Dokument" : "Dokumente"}
                    </span>
                  </div>
                </div>
              </div>
              <button
                id="btn-stakeholder-filter-docs"
                type="button"
                class="btn btn-soft btn-sm"
                onClick={() => onFilterLibraryByStakeholder(selected)}
                title="Alle Dokumente dieses Stakeholders in der Dokumentenliste filtern"
              >
                <FolderIcon size={14} />
                <span>In Dokumenten filtern</span>
              </button>
            </header>

            {/* Finance & Reference KPI Overview */}
            <div class="stakeholder-kpi-grid">
              <div class="kpi-card">
                <div class="kpi-label">
                  <CreditCardIcon size={14} />
                  <span>Gesamtbetrag</span>
                </div>
                <div class="kpi-value" style={{ fontSize: "22px" }}>
                  {selected.total_amount_cents > 0
                    ? formatAmountCents(selected.total_amount_cents, selected.currency)
                    : "–"}
                </div>
                <div class="kpi-sub">
                  {selected.total_amount_cents > 0
                    ? `Summe über erfasste Beträge`
                    : "Keine Beträge erfasst"}
                </div>
              </div>

              <div class="kpi-card">
                <div class="kpi-label">
                  <HashIcon size={14} />
                  <span>Referenzen</span>
                </div>
                <div class="kpi-value" style={{ fontSize: "22px" }}>
                  {selected.order_refs.length + selected.invoice_refs.length}
                </div>
                <div class="kpi-sub">
                  {selected.order_refs.length} Auftrag · {selected.invoice_refs.length}{" "}
                  Rechnung
                </div>
              </div>

              <div class="kpi-card">
                <div class="kpi-label">
                  <CreditCardIcon size={14} />
                  <span>Kontonummern</span>
                </div>
                <div class="kpi-value" style={{ fontSize: "22px" }}>
                  {selected.ibans.length}
                </div>
                <div class="kpi-sub">
                  {selected.ibans.length > 0
                    ? "IBANs mit 1-Klick kopierbar"
                    : "Keine IBAN hinterlegt"}
                </div>
              </div>
            </div>

            {/* Finanz- & Referenzübersicht Panel */}
            {(selected.ibans.length > 0 ||
              selected.order_refs.length > 0 ||
              selected.invoice_refs.length > 0) && (
              <section class="panel-card">
                <div class="panel-card-head">
                  <h2>Finanz- &amp; Referenzübersicht</h2>
                </div>

                {selected.ibans.length > 0 && (
                  <div class="inspector-section">
                    <div class="inspector-section-title">Kontonummern / IBANs</div>
                    <div class="iban-chip-list">
                      {selected.ibans.map((iban) => {
                        const formatted = formatIban(iban);
                        const copied = copiedIban === iban;
                        return (
                          <div key={iban} class="iban-chip">
                            <span class="iban-code">{formatted}</span>
                            <button
                              type="button"
                              class="btn btn-sm"
                              onClick={() => handleCopyIban(iban)}
                              title="IBAN kopieren"
                            >
                              {copied ? <CheckIcon size={13} /> : <CopyIcon size={13} />}
                              <span>{copied ? "Kopiert" : "Kopieren"}</span>
                            </button>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}

                {(selected.order_refs.length > 0 || selected.invoice_refs.length > 0) && (
                  <div class="stakeholder-refs-grid">
                    {selected.order_refs.length > 0 && (
                      <div class="inspector-section">
                        <div class="inspector-section-title">
                          Auftrags- / Kundennummern
                        </div>
                        <div class="ref-pill-group">
                          {selected.order_refs.map((ref) => (
                            <span key={ref} class="ref-pill">
                              <HashIcon size={12} />
                              <span>{ref}</span>
                            </span>
                          ))}
                        </div>
                      </div>
                    )}

                    {selected.invoice_refs.length > 0 && (
                      <div class="inspector-section">
                        <div class="inspector-section-title">Rechnungsreferenzen</div>
                        <div class="ref-pill-group">
                          {selected.invoice_refs.map((ref) => (
                            <span key={ref} class="ref-pill">
                              <HashIcon size={12} />
                              <span>{ref}</span>
                            </span>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </section>
            )}

            {/* Themen, Dokumentarten & Zusammenfassung */}
            <section class="panel-card">
              <div class="panel-card-head">
                <h2>Überblick &amp; Themen</h2>
              </div>

              {(selected.doc_types.length > 0 || selected.topics.length > 0) && (
                <div class="doc-struct-row" style={{ marginTop: 0 }}>
                  {selected.doc_types.map((dt) => (
                    <span key={`dt-${dt}`} class="meta-pill type">
                      <TagIcon size={11} />
                      <span>{dt}</span>
                    </span>
                  ))}
                  {selected.topics.map((topic) => (
                    <span key={`tp-${topic}`} class="meta-pill">
                      <span>{topic}</span>
                    </span>
                  ))}
                </div>
              )}

              {selected.summary ? (
                <div class="summary-box">{selected.summary}</div>
              ) : (
                <p class="muted-hint">
                  Noch keine aggregierte Zusammenfassung vorhanden.
                </p>
              )}
            </section>

            {/* Zugehörige Dokumente */}
            <section class="panel-card">
              <div class="panel-card-head">
                <h2>Zugehörige Dokumente ({selected.documents.length})</h2>
              </div>

              <div class="stakeholder-doc-list">
                {selected.documents.map((doc) => (
                  <div key={doc.name} class="stakeholder-doc-item">
                    <div class="stakeholder-doc-main">
                      <div class="stakeholder-doc-title">{doc.name}</div>
                      <div class="doc-struct-row">
                        {doc.doc_type && (
                          <span class="meta-pill type">{doc.doc_type}</span>
                        )}
                        {doc.topic && <span class="meta-pill">{doc.topic}</span>}
                        {doc.doc_date && (
                          <span class="meta-pill">
                            <CalendarIcon size={11} />
                            <span>{formatDocDate(doc.doc_date)}</span>
                          </span>
                        )}
                        {doc.amount_display && (
                          <span class="meta-pill amount">{doc.amount_display}</span>
                        )}
                        {doc.order_ref && (
                          <span class="meta-pill ref">Auftrag: {doc.order_ref}</span>
                        )}
                        {doc.invoice_ref && (
                          <span class="meta-pill ref">Rg.: {doc.invoice_ref}</span>
                        )}
                      </div>
                      {doc.summary && (
                        <p class="doc-summary" style={{ marginTop: "4px" }}>
                          {doc.summary}
                        </p>
                      )}
                    </div>
                    <div class="stakeholder-doc-actions">
                      <button
                        type="button"
                        class="btn btn-sm btn-soft"
                        onClick={() => onOpenViewer(doc.name)}
                        title="Dokument direkt im Betrachter öffnen"
                      >
                        <EyeIcon size={14} />
                        <span>Ansehen</span>
                      </button>
                      <button
                        type="button"
                        class="btn btn-sm"
                        onClick={() => onOpenDocumentInLibrary(doc.name)}
                        title="Dokument im Detail-Inspektor öffnen"
                      >
                        <span>Details</span>
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            </section>
          </div>
        ) : (
          <div class="center-state">
            <p class="muted-hint">Wähle links einen Stakeholder aus.</p>
          </div>
        )}
      </section>
    </div>
  );
}
