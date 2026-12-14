import type { BrainTask, ChartTab, InBasketItem } from "../data/samplePatients";

export interface BrainHourBucket {
  hour: number;
  hourLabel: string;
  tasks: BrainTask[];
}

export function buildBrainHourBuckets(
  shiftStartHour: number,
  durationHours: 8 | 12,
  tasks: readonly BrainTask[],
): BrainHourBucket[] {
  const buckets: BrainHourBucket[] = [];
  for (let offset = 0; offset < durationHours; offset += 1) {
    const hour = (shiftStartHour + offset) % 24;
    const hourLabel = `${String(hour).padStart(2, "0")}:00`;
    buckets.push({
      hour,
      hourLabel,
      tasks: tasks.filter((t) => t.hour === hour),
    });
  }
  return buckets;
}

interface TheBrainTimelineProps {
  patientName: string;
  shiftHours: 8 | 12;
  tasks: readonly BrainTask[];
  inBasketItems: readonly InBasketItem[];
  onJumpToTab: (tab: ChartTab) => void;
  onAcknowledgeInBasket: (id: string) => void;
  acknowledgedIds: ReadonlySet<string>;
  onClose: () => void;
}

export function TheBrainTimeline({
  patientName,
  shiftHours,
  tasks,
  inBasketItems,
  onJumpToTab,
  onAcknowledgeInBasket,
  acknowledgedIds,
  onClose,
}: TheBrainTimelineProps) {
  const buckets = buildBrainHourBuckets(7, shiftHours, tasks);

  return (
    <section className="panel" aria-label="Epic The Brain 12-Hour Timeline and InBasket">
      <div className="row-between">
        <div>
          <h3>The Brain ({shiftHours}-Hour Nursing Timeline) — {patientName}</h3>
          <span className="muted">
            Click any scheduled task to jump directly to Bedside MAR, Flowsheets, or Orders.
          </span>
        </div>
        <button type="button" className="btn-link" onClick={onClose}>
          Close The Brain
        </button>
      </div>

      <div className="brain-grid" role="region" aria-label="Hourly Nursing Task Grid">
        {buckets.map((b) => (
          <div key={b.hourLabel} className="brain-col">
            <div className="brain-hour tabular-nums">{b.hourLabel}</div>
            <div className="brain-tasks">
              {b.tasks.length === 0 ? (
                <span className="muted">—</span>
              ) : (
                b.tasks.map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    className={
                      t.status === "OVERDUE"
                        ? "badge badge-alert brain-task-btn"
                        : t.status === "DONE"
                          ? "badge badge-info brain-task-btn"
                          : "badge badge-warn brain-task-btn"
                    }
                    onClick={() =>
                      onJumpToTab(
                        t.category === "MED"
                          ? "MAR"
                          : t.category === "LAB"
                            ? "Orders"
                            : "Flowsheet",
                      )
                    }
                  >
                    {t.status === "OVERDUE" ? "⚠ OVERDUE" : t.status === "DONE" ? "✓ DONE" : "◷ DUE"}{" "}
                    • [{t.category}] {t.label}
                  </button>
                ))
              )}
            </div>
          </div>
        ))}
      </div>

      <div className="card-box">
        <h4>InBasket Queue (Critical Results &amp; Attending Cosigns)</h4>
        <div className="summary-stack">
          {inBasketItems.map((item) => {
            const done = acknowledgedIds.has(item.id);
            return (
              <div key={item.id} className="row-between">
                <div>
                  <span className={item.urgent && !done ? "badge badge-alert" : "badge badge-info"}>
                    {done ? "✓ REVIEWED" : item.kind}
                  </span>{" "}
                  <strong>{item.title}</strong>
                  <div className="muted">{item.detail}</div>
                </div>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={done}
                  onClick={() => onAcknowledgeInBasket(item.id)}
                >
                  {done ? "Reviewed" : "Mark Reviewed"}
                </button>
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}
