import type { AgentRun, AgentRunStep } from '@atp/shared';
import styles from '../admin.module.css';

const number = new Intl.NumberFormat('vi-VN');
const seconds = new Intl.NumberFormat('vi-VN', { maximumFractionDigits: 1 });

/** Thời lượng từ api (ms), dưới 1 giây hiện ms, còn lại hiện giây. */
export function formatMs(ms: number): string {
  return ms < 1000 ? `${number.format(ms)} ms` : `${seconds.format(ms / 1000)} s`;
}

const OUTCOME_LABEL: ReadonlyMap<string, string> = new Map([
  ['question', 'Hỏi lại'],
  ['candidates', 'Đề xuất điểm'],
  ['complete', 'Lịch đạt luật'],
  ['draft', 'Lịch nháp'],
  ['plan-spent', 'Hết phần của kế hoạch'],
  ['timeout', 'Quá thời gian'],
  ['agent-unavailable', 'Gateway lỗi'],
  ['agent-failed', 'Agent không trả lời được'],
  ['store-error', 'Lỗi dữ liệu'],
]);

/** `outcome` là chuỗi mở (agent.md 4.10): giá trị web chưa biết thì hiện nguyên mã. */
export function outcomeLabel(outcome: string): string {
  return OUTCOME_LABEL.get(outcome) ?? outcome;
}

const LIMIT_LABEL: ReadonlyMap<string, string> = new Map([
  ['tool-calls', 'Hết lượt gọi tool (12 của kế hoạch, hay 7 của bước đề xuất)'],
  ['deadline', 'Hết 90 giây của kế hoạch'],
  ['repairs', 'Hết 2 vòng sửa mà lịch còn vi phạm'],
  ['plan-spent', 'Kế hoạch đã hết phần của bước đề xuất'],
  ['server-schedule', 'Lịch do server tự xếp'],
]);

/** `limitHit` là chuỗi mở (agent.md 4.10): giá trị web chưa biết thì hiện nguyên mã. */
export function limitLabel(limit: string): string {
  return LIMIT_LABEL.get(limit) ?? limit;
}

/** Kết quả tốt (không lỗi, không quá giờ) hiện màu thường, còn lại màu cảnh báo. */
export function outcomeIsGood(outcome: string): boolean {
  return ['question', 'candidates', 'complete'].includes(outcome);
}

const KIND_LABEL: ReadonlyMap<string, string> = new Map([
  ['model', 'Gọi model'],
  ['tool', 'Gọi tool'],
  ['validator', 'Kiểm tra luật'],
  ['repair', 'Vòng sửa'],
]);

function stringList(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string') : [];
}

function tokens(value: unknown): string {
  return typeof value === 'number' ? number.format(value) : 'không báo';
}

/** Kết quả của bước theo `kind` (agent.md 4.10): với tool, `ok` là cấu trúc tham số đúng. */
function okLabel(step: AgentRunStep): string {
  switch (step.kind) {
    case 'model':
      return step.ok ? 'Có trả lời' : 'Không trả lời';
    case 'tool':
      return step.ok ? 'Cấu trúc đúng' : 'Cấu trúc sai';
    case 'validator':
      return step.ok ? 'Không vi phạm' : 'Có vi phạm';
    default:
      return step.ok ? 'Xong' : 'Lỗi';
  }
}

/** `model`: the run's model (agent.md 4.10 AgentRun `model`), the same for every model call of the turn. */
function StepDetail({ step, model }: { step: AgentRunStep; model: string | null }) {
  const d = step.detail;
  switch (step.kind) {
    case 'model':
      return (
        <span>
          {model ?? 'model chưa cấu hình'} ·{' '}
          {typeof d.outcome === 'string' ? `${d.outcome} · ` : ''}
          Token vào {tokens(d.promptTokens)}, ra {tokens(d.completionTokens)}
        </span>
      );
    case 'tool': {
      const flags = [
        d.seeded === true ? 'server tự chạy' : null,
        d.cached === true ? 'trả lại từ cache' : null,
        d.refused === true ? 'bị từ chối (hết lượt gọi tool)' : null,
      ].filter((f): f is string => f !== null);
      return (
        <span>
          {flags.length > 0 ? flags.join(', ') : 'model gọi'}
          {typeof d.error === 'string' && ` · Lỗi tham số: ${d.error}`}
        </span>
      );
    }
    case 'validator': {
      const rules = stringList(d.violations);
      return <span>{rules.length > 0 ? `Vi phạm: ${rules.join(', ')}` : 'Không vi phạm'}</span>;
    }
    case 'repair':
      return <span>Gửi lại vì: {stringList(d.rules).join(', ') || 'không rõ'}</span>;
    default:
      return null;
  }
}

/**
 * Các bước của một lượt theo `seq` (agent.md 4.10), mỗi bước một dòng với thanh thời gian tính trên cả
 * lượt. Bước có `kind` web chưa biết được bỏ qua, như contract nói.
 */
export function TraceTimeline({ run }: { run: AgentRun }) {
  const steps = run.steps.filter((s) => KIND_LABEL.has(s.kind)).sort((a, b) => a.seq - b.seq);
  if (steps.length === 0) {
    return <p className={styles.meta}>Lượt này không ghi bước nào.</p>;
  }
  const total = Math.max(run.elapsedMs, ...steps.map((s) => s.startMs + s.durationMs), 1);
  const percent = (ms: number) => `${Math.min(100, (ms / total) * 100)}%`;

  return (
    <ol className={styles.timeline} aria-label="Các bước của lượt">
      {steps.map((s) => (
        <li key={s.seq} className={styles.step} data-kind={s.kind} data-ok={s.ok}>
          <div className={styles.stepHead}>
            <span className={styles.stepSeq}>#{s.seq}</span>
            <span className={styles.stepKind}>{KIND_LABEL.get(s.kind)}</span>
            <span className={styles.stepName}>{s.name}</span>
            <span className={`${styles.badge} ${s.ok ? '' : styles.badgeDanger}`}>
              {okLabel(s)}
            </span>
          </div>
          <div className={styles.stepMeta}>
            <span>
              +{formatMs(s.startMs)} · {formatMs(s.durationMs)}
            </span>
            <StepDetail step={s} model={run.model ?? null} />
          </div>
          <div className={styles.stepTrack} aria-hidden="true">
            <span
              className={styles.stepBar}
              style={{ marginLeft: percent(s.startMs), width: percent(s.durationMs) }}
            />
          </div>
        </li>
      ))}
    </ol>
  );
}
