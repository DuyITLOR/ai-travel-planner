'use client';

import type { Itinerary } from '@atp/shared';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useRef, useState } from 'react';
import { conversationHref } from '@/lib/agent/history';
import { SIGN_IN_PATH, tripPath } from '@/lib/auth/routes';
import { deleteItinerary } from '@/lib/itinerary/api';
import { type Failure, describeFailure } from '@/lib/itinerary/failure';
import { type PlannerPlace, draftFrom } from '@/lib/itinerary/manual';
import { weekdayName } from '@/lib/itinerary/request';
import { routeDays } from '@/lib/itinerary/route';
import type { GroupOption } from '@/lib/trips/groups';
import { checkedRulesLine } from '@/lib/itinerary/ruleWarnings';
import styles from '../itinerary.module.css';
import { RuleWarnings } from '../RuleWarnings';
import { ManualBuilder } from '../ManualBuilder';
import { RouteMap } from '../RouteMap';
import { CostPanel, ScheduleTimeline, vnd } from '../ScheduleTimeline';

const LIST_PATH = '/itinerary';

/**
 * Trang một lịch đã lưu: xem lịch và chi phí (tính lại lúc đọc), sửa bằng màn xếp thủ công, xoá.
 * Lịch Agent dựng và lịch tự xếp dùng chung trang này. Lịch của nhóm thì mọi thành viên sửa được
 * (itineraries.md 4.5); chỉ người lưu xoá hay đưa lịch ra khỏi nhóm.
 */
export function SavedItinerary({
  initial,
  places,
  groups,
}: {
  initial: Itinerary;
  places: PlannerPlace[];
  groups: GroupOption[];
}) {
  const router = useRouter();
  const [itinerary, setItinerary] = useState(initial);
  const [editing, setEditing] = useState(false);
  /** Xoá cần bấm hai lần: lần đầu chỉ hỏi lại. */
  const [confirming, setConfirming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [justSaved, setJustSaved] = useState(false);
  const draftKey = useRef(0);

  const { request } = itinerary;
  const canEdit = itinerary.canEdit ?? itinerary.mine;
  const group = itinerary.tripId ? groups.find((g) => g.id === itinerary.tripId) : undefined;
  const multi = itinerary.days.length > 1;
  const last = itinerary.days[itinerary.days.length - 1]?.day ?? request.day;
  const subtitle = [
    `${weekdayName(request.day) ?? ''} ${request.day}`.trim() +
      (multi ? ` → ${weekdayName(last) ?? ''} ${last} (${itinerary.days.length} ngày)` : ''),
    `${request.start}–${request.end}`,
    `${request.people} người`,
  ].join(' · ');

  async function remove() {
    setDeleting(true);
    setFailure(null);
    try {
      await deleteItinerary(itinerary.id);
      router.push(LIST_PATH);
      router.refresh();
    } catch (e) {
      setFailure(describeFailure(e));
      setDeleting(false);
      setConfirming(false);
    }
  }

  return (
    <main className={styles.page}>
      <div className={styles.head}>
        <h1 className={styles.title}>{editing ? 'Chỉnh sửa lịch' : itinerary.title}</h1>
        <span className={styles.subtitle}>{editing ? itinerary.title : subtitle}</span>
      </div>

      {failure && (
        <div role="alert" className={styles.alert}>
          <strong>{failure.text}</strong>
          {failure.signIn && <Link href={SIGN_IN_PATH}>Đăng nhập lại</Link>}
        </div>
      )}

      {editing ? (
        <ManualBuilder
          places={places}
          itineraryId={itinerary.id}
          source={itinerary.source === 'agent' ? 'agent' : 'manual'}
          conversationId={itinerary.conversationId}
          groups={groups}
          tripId={itinerary.tripId}
          version={itinerary.version}
          lockTarget={!itinerary.mine}
          onConflictView={(current) => {
            setItinerary(current);
            setEditing(false);
            setJustSaved(false);
            router.refresh();
          }}
          initial={{
            title: itinerary.title,
            origin: itinerary.origin,
            request: itinerary.request,
            days: itinerary.days.map((d) =>
              draftFrom(d.stops, () => `stop-${(draftKey.current += 1)}`),
            ),
          }}
          backLabel="Huỷ chỉnh sửa"
          onBack={() => setEditing(false)}
          onSaved={(saved) => {
            setItinerary(saved);
            setEditing(false);
            setJustSaved(true);
            // Danh sách ở /itinerary đọc lại tên và giờ mới.
            router.refresh();
          }}
        />
      ) : (
        <>
          {itinerary.violations.length > 0 ? (
            <div role="alert" className={styles.alert}>
              <strong>
                Lịch này đang vướng {itinerary.violations.length} luật với dữ liệu địa điểm hiện tại
              </strong>
              <ul>
                {itinerary.violations.map((v, i) => (
                  <li key={`${v.rule}-${v.placeId ?? ''}-${i}`}>
                    {multi && v.day
                      ? `Ngày ${itinerary.days.findIndex((d) => d.day === v.day) + 1}: `
                      : ''}
                    {v.message}
                  </li>
                ))}
              </ul>
            </div>
          ) : (
            <div role="status" className={styles.ok}>
              <strong>{justSaved ? 'Đã lưu thay đổi' : 'Lịch đã lưu'}</strong>
              <span>Đạt mọi luật: {checkedRulesLine(itinerary.warnings)}</span>
            </div>
          )}
          <RuleWarnings
            warnings={itinerary.warnings}
            label={(w) =>
              multi && w.day ? `Ngày ${itinerary.days.findIndex((d) => d.day === w.day) + 1}: ` : ''
            }
          />

          <div className={styles.layout}>
            <section className={styles.card} aria-labelledby="saved-day">
              <h2 id="saved-day" className={styles.sr}>
                Lịch trong ngày
              </h2>
              {itinerary.origin && (
                <p className={styles.agentLine}>Xuất phát từ: {itinerary.origin}</p>
              )}
              {places.length > 0 && (
                <RouteMap
                  days={routeDays(
                    itinerary.days.map((d) => ({ day: d.day, stops: d.stops })),
                    places,
                  )}
                />
              )}
              {multi ? (
                itinerary.days.map((d, i) => (
                  <section key={d.day} aria-labelledby={`saved-day-${i}`}>
                    <h3 id={`saved-day-${i}`} className={styles.dayHead}>
                      Ngày {i + 1} · {weekdayName(d.day)} {d.day}
                      <small>Mỗi người {vnd(d.cost.perPersonVnd)}</small>
                    </h3>
                    <ScheduleTimeline stops={d.stops} reportFrom={itinerary.id} />
                  </section>
                ))
              ) : (
                <ScheduleTimeline stops={itinerary.stops} reportFrom={itinerary.id} />
              )}
            </section>

            <aside className={styles.aside}>
              <CostPanel cost={itinerary.cost} dayCount={itinerary.days.length} />
              {itinerary.tripId && (
                <p className={styles.agentLine}>
                  Đã lưu vào{' '}
                  <Link href={tripPath(itinerary.tripId)}>
                    {group ? `nhóm “${group.name}”` : 'một nhóm'}
                  </Link>
                  : chi phí và luật tính với số người, tổng ngân sách và cap thấp nhất hiện tại của
                  nhóm.
                </p>
              )}
              {itinerary.updatedBy && (
                <p className={styles.footNote}>
                  Lưu gần nhất: {itinerary.updatedBy.displayName ?? 'một thành viên'}
                  {itinerary.version !== undefined && ` · phiên bản ${itinerary.version}`}
                </p>
              )}
              <div className={styles.actions}>
                {canEdit && (
                  <button
                    type="button"
                    className={styles.submit}
                    onClick={() => {
                      setJustSaved(false);
                      setFailure(null);
                      setEditing(true);
                    }}
                  >
                    Sửa
                  </button>
                )}
                {itinerary.mine ? (
                  <>
                    {confirming ? (
                      <div className={styles.actionRow}>
                        <button
                          type="button"
                          className={`${styles.secondary} ${styles.danger}`}
                          disabled={deleting}
                          onClick={() => void remove()}
                        >
                          {deleting ? 'Đang xoá…' : 'Xoá hẳn'}
                        </button>
                        <button
                          type="button"
                          className={styles.secondary}
                          disabled={deleting}
                          onClick={() => setConfirming(false)}
                        >
                          Giữ lại
                        </button>
                      </div>
                    ) : (
                      <button
                        type="button"
                        className={styles.secondary}
                        onClick={() => setConfirming(true)}
                      >
                        Xoá lịch
                      </button>
                    )}
                    {confirming && (
                      <p className={styles.footNote}>Xoá rồi không khôi phục được lịch này.</p>
                    )}
                  </>
                ) : (
                  <p className={styles.footNote}>
                    {canEdit
                      ? 'Lịch của một thành viên khác trong nhóm: bạn sửa được, chỉ người lưu xoá hay đưa lịch ra khỏi nhóm.'
                      : 'Lịch của một thành viên khác trong nhóm: bạn xem được, chỉ người lưu sửa hay xoá.'}
                  </p>
                )}
                <p className={styles.footNote}>
                  <Link href={LIST_PATH}>Tất cả lịch trình</Link>
                  {itinerary.conversationId && (
                    <>
                      {' · '}
                      <Link href={conversationHref(itinerary.conversationId)}>
                        Cuộc chat đã dựng lịch này
                      </Link>
                    </>
                  )}
                </p>
              </div>
            </aside>
          </div>
        </>
      )}
    </main>
  );
}
