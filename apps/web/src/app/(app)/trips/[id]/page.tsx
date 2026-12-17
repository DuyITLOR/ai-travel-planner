import { TRIP_MAX_MEMBERS, inviteLink } from '@atp/shared';
import type { Metadata } from 'next';
import { headers } from 'next/headers';
import Link from 'next/link';
import { notFound } from 'next/navigation';
import { ArrowLeftIcon } from '@/components/icons/ArrowLeftIcon';
import { CalendarIcon } from '@/components/icons/CalendarIcon';
import { ChevronRightIcon } from '@/components/icons/ChevronRightIcon';
import { FlagIcon } from '@/components/icons/FlagIcon';
import { RouteIcon } from '@/components/icons/RouteIcon';
import { UserPlusIcon } from '@/components/icons/UserPlusIcon';
import { UsersIcon } from '@/components/icons/UsersIcon';
import { WalletIcon } from '@/components/icons/WalletIcon';
import { ApiProblem } from '@/lib/api-server';
import { TRIPS_PATH } from '@/lib/auth/routes';
import { itineraryHref } from '@/lib/itinerary/api';
import { getTrip, listTripItineraries } from '@/lib/trips/api';
import { AvatarStack } from '../AvatarStack';
import { MemberAvatar } from '../MemberAvatar';
import { SeatMeter } from '../SeatMeter';
import {
  deleteTripAction,
  leaveTripAction,
  newInviteAction,
  removeMemberAction,
  setMyCapAction,
  transferTripAction,
  updateTripAction,
} from '../actions';
import { vnTime, vnd } from '../format';
import styles from '../trips.module.css';
import { ConfirmButton } from './ConfirmButton';
import { InviteDialog } from './InviteDialog';
import { InviteTrigger } from './InviteTrigger';
import { CapForm, TripSettingsForm } from './TripForms';

export const metadata: Metadata = { title: 'Nhóm đi chơi · AI Travel Planner' };

/** Origin của web cho link mời: NEXT_PUBLIC_SITE_URL, không có thì host của request. */
async function siteOrigin(): Promise<string> {
  const fromEnv = process.env.NEXT_PUBLIC_SITE_URL;
  if (fromEnv) return fromEnv.replace(/\/+$/, '');
  const h = await headers();
  // Sau reverse proxy (bản deploy VPS) host thật ở x-forwarded-*, có thể là danh sách
  // "a, b": lấy giá trị đầu, như publicUrl của lib/auth/public-url.ts.
  const host = first(h.get('x-forwarded-host')) ?? h.get('host') ?? 'localhost:3000';
  const proto =
    first(h.get('x-forwarded-proto')) ?? (host.startsWith('localhost') ? 'http' : 'https');
  return `${proto}://${host}`;
}

function first(header: string | null): string | null {
  const v = header?.split(',')[0]?.trim();
  return v ? v : null;
}

export default async function TripPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const trip = await getTrip(id).catch((e: unknown) => {
    // Không có nhóm, hay không phải thành viên: api trả cùng một 404 (contract mục 2).
    if (e instanceof ApiProblem && (e.slug === 'trip-not-found' || e.slug === 'validation')) {
      notFound();
    }
    const what = e instanceof Error ? e.message : String(e);
    console.warn(`[trips] load trip failed: ${what}`);
    return null;
  });

  if (!trip) {
    return (
      <main className={styles.page}>
        <div className={styles.wrap}>
          <p role="alert" className={styles.alert}>
            Chưa tải được nhóm này. <Link href={TRIPS_PATH}>Quay lại danh sách</Link> rồi thử lại
            sau ít phút.
          </p>
        </div>
      </main>
    );
  }

  // Đọc lỗi thì trang nhóm vẫn hiện, phần lịch báo chưa tải được.
  const plans = await listTripItineraries(trip.id)
    .then((list) => list.itineraries)
    .catch((e: unknown) => {
      const what = e instanceof Error ? e.message : String(e);
      console.warn(`[trips] load trip itineraries failed: ${what}`);
      return null;
    });
  const me = trip.members.find((m) => m.isMe);
  const owner = trip.members.find((m) => m.isOwner);
  const isOwner = me?.isOwner ?? false;
  const link = trip.invite ? inviteLink(await siteOrigin(), trip.invite.token) : null;
  // Người đang giữ mức thấp nhất: api trả sẵn `lowestCapVnd`, ở đây chỉ so bằng để gắn nhãn.
  const lowest =
    trip.lowestCapVnd === null ? [] : trip.members.filter((m) => m.capVnd === trip.lowestCapVnd);
  const planHref = `/itinerary?trip=${encodeURIComponent(trip.id)}`;
  const seatsLeft = TRIP_MAX_MEMBERS - trip.members.length;

  return (
    <main className={styles.page}>
      <div className={styles.wrap}>
        <header className={styles.hero}>
          <div className={styles.heroText}>
            <Link href={TRIPS_PATH} className={styles.back}>
              <ArrowLeftIcon size={16} />
              Tất cả nhóm
            </Link>
            <h1 className={styles.title}>{trip.name}</h1>
            <p className={styles.heroMeta}>
              <AvatarStack members={trip.members} />
              <span>
                {trip.members.length} / {TRIP_MAX_MEMBERS} thành viên
                {owner ? ` · ${owner.isMe ? 'bạn' : owner.displayName} tạo nhóm` : ''}
              </span>
            </p>
          </div>
          <Link href={planHref} className={`${styles.submit} ${styles.buttonLink}`}>
            <RouteIcon size={18} />
            Lập lịch cho nhóm
          </Link>
        </header>

        <dl className={styles.stats}>
          <div className={styles.stat}>
            <dt>
              <span className={styles.iconChip}>
                <WalletIcon size={18} />
              </span>
              Tổng ngân sách
            </dt>
            <dd>{vnd(trip.budgetVnd)}</dd>
            <dd className={styles.statNote}>Lịch của nhóm không vượt số này</dd>
          </div>
          <div className={styles.stat}>
            <dt>
              <span className={styles.iconChip}>
                <FlagIcon size={18} />
              </span>
              Mức chi thấp nhất
            </dt>
            <dd>{trip.lowestCapVnd === null ? 'Chưa ai đặt' : vnd(trip.lowestCapVnd)}</dd>
            <dd className={styles.statNote}>
              {lowest.length > 0
                ? `Của ${lowest.map((m) => (m.isMe ? 'bạn' : m.displayName)).join(', ')}`
                : 'Không ai phải chi quá mức này'}
            </dd>
          </div>
          <div className={styles.stat}>
            <dt>
              <span className={styles.iconChip}>
                <UsersIcon size={18} />
              </span>
              Thành viên
            </dt>
            <dd>
              {trip.members.length} / {TRIP_MAX_MEMBERS}
            </dd>
            <dd className={styles.statNote}>
              <SeatMeter taken={trip.members.length} />
            </dd>
          </div>
        </dl>

        <div className={styles.grid}>
          <div className={styles.mainColumn}>
            <section className={styles.card} aria-labelledby="members">
              <div className={styles.sectionHead}>
                <h2 id="members" className={styles.cardTitle}>
                  Thành viên
                </h2>
                <span className={styles.headActions}>
                  <span className={styles.count}>
                    {trip.members.length} / {TRIP_MAX_MEMBERS}
                  </span>
                  {seatsLeft > 0 ? (
                    <InviteTrigger className={styles.iconButton} label="Mời bạn bè">
                      <UserPlusIcon size={18} />
                    </InviteTrigger>
                  ) : null}
                </span>
              </div>
              <ul className={styles.memberList}>
                {trip.members.map((m) => (
                  <li key={m.userId} className={styles.member}>
                    <MemberAvatar
                      name={m.displayName}
                      seed={m.userId}
                      avatarPath={m.avatarPath ?? null}
                    />
                    <span className={styles.memberMain}>
                      <span className={styles.memberName}>
                        {m.displayName}
                        {m.isMe ? <span className={styles.badgeBrand}>Bạn</span> : null}
                      </span>
                      <span className={styles.memberRole}>
                        {m.isOwner ? 'Người tạo nhóm' : 'Thành viên'}
                      </span>
                    </span>
                    <span className={styles.capCell}>
                      {m.capVnd === null ? (
                        <span className={styles.capNone}>Chưa đặt mức chi</span>
                      ) : (
                        <>
                          <span className={styles.capValue}>{vnd(m.capVnd)}</span>
                          <span className={styles.capLabel}>
                            {lowest.includes(m) ? 'Thấp nhất nhóm' : 'Tối đa'}
                          </span>
                        </>
                      )}
                    </span>
                    {isOwner && !m.isMe ? (
                      <span className={styles.memberActions}>
                        <ConfirmButton
                          action={transferTripAction.bind(null, trip.id, m.userId)}
                          trigger="Chuyển quyền"
                          triggerLabel={`Chuyển quyền người tạo cho ${m.displayName}`}
                          title={`Chuyển quyền cho ${m.displayName}?`}
                          confirmLabel="Chuyển quyền"
                          busyLabel="Đang chuyển…"
                          danger={false}
                        >
                          <p>
                            {m.displayName} sẽ là người tạo nhóm: đổi tên, tổng ngân sách, link mời,
                            mời người ra và xoá nhóm. Bạn vẫn ở trong nhóm như một thành viên, giữ
                            mức chi của mình, và từ đó rời nhóm được.
                          </p>
                        </ConfirmButton>
                        <ConfirmButton
                          action={removeMemberAction.bind(null, trip.id, m.userId)}
                          trigger="Mời ra"
                          triggerLabel={`Mời ${m.displayName} ra khỏi nhóm`}
                          variant="dangerOutline"
                          title={`Mời ${m.displayName} ra khỏi nhóm?`}
                          confirmLabel="Mời ra"
                          busyLabel="Đang mời ra…"
                        >
                          <p>
                            Các lịch {m.displayName} đã lưu vào nhóm sẽ bị xoá hẳn, không khôi phục
                            được.
                          </p>
                          <p>
                            Link mời hiện tại vẫn dùng được: muốn chặn vào lại thì bấm Mời bạn bè
                            rồi Tạo link mới.
                          </p>
                        </ConfirmButton>
                      </span>
                    ) : null}
                  </li>
                ))}
              </ul>
            </section>

            <section className={styles.card} aria-labelledby="plans-title">
              <div className={styles.sectionHead}>
                <h2 id="plans-title" className={styles.cardTitle}>
                  Lịch trình của nhóm
                </h2>
                {plans && plans.length > 0 ? (
                  <span className={styles.count}>{plans.length} lịch</span>
                ) : null}
              </div>
              {plans === null ? (
                <p role="alert" className={styles.alert}>
                  Chưa tải được lịch của nhóm. Tải lại trang sau ít phút.
                </p>
              ) : plans.length === 0 ? (
                <div className={styles.empty}>
                  <span className={styles.emptyIcon}>
                    <CalendarIcon size={26} />
                  </span>
                  <p className={styles.emptyTitle}>Nhóm chưa có lịch nào</p>
                  <p className={styles.hint}>
                    Lập lịch rồi bấm Lưu và chọn nhóm này. Server kiểm tra lại với tổng ngân sách và
                    mức chi thấp nhất trước khi lưu.
                  </p>
                  <Link href={planHref} className={`${styles.secondary} ${styles.buttonLink}`}>
                    <RouteIcon size={18} />
                    Lập lịch đầu tiên
                  </Link>
                </div>
              ) : (
                <ul className={styles.planList}>
                  {plans.map((p) => (
                    <li key={p.id}>
                      <Link href={itineraryHref(p.id)} className={styles.planRow}>
                        <span className={styles.iconChip}>
                          <CalendarIcon size={18} />
                        </span>
                        <span className={styles.planMain}>
                          <span className={styles.planTitle}>{p.title}</span>
                          <span className={styles.tripMeta}>
                            {p.day}
                            {p.dayCount > 1 ? ` · ${p.dayCount} ngày` : ''} · {p.start}–{p.end} ·{' '}
                            {p.stopCount} điểm
                          </span>
                        </span>
                        <ChevronRightIcon size={18} className={styles.rowChevron} />
                      </Link>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          </div>

          <aside className={styles.sideColumn} aria-label="Thao tác của bạn">
            <section className={styles.card} aria-labelledby="my-cap-title">
              <h2 id="my-cap-title" className={styles.cardTitle}>
                Mức chi của bạn
              </h2>
              {me && me.capVnd === null ? (
                <p className={styles.nudge}>
                  Bạn chưa đặt mức chi. Đặt để lịch của nhóm không bắt bạn chi quá sức.
                </p>
              ) : null}
              <CapForm action={setMyCapAction.bind(null, trip.id)} capVnd={me?.capVnd ?? null} />
            </section>

            {isOwner ? (
              <details className={`${styles.card} ${styles.settings}`}>
                <summary className={styles.settingsSummary}>
                  <span>
                    <span className={styles.cardTitle}>Tên và tổng ngân sách</span>
                    <span className={styles.hint}>Chỉ người tạo nhóm đổi được.</span>
                  </span>
                  <ChevronRightIcon size={18} className={styles.settingsChevron} />
                </summary>
                <TripSettingsForm
                  action={updateTripAction.bind(null, trip.id)}
                  name={trip.name}
                  budgetVnd={trip.budgetVnd}
                />
              </details>
            ) : null}

            <section
              className={`${styles.card} ${styles.dangerCard}`}
              aria-labelledby="leave-title"
            >
              <h2 id="leave-title" className={styles.cardTitle}>
                {isOwner ? 'Rời hoặc xoá nhóm' : 'Rời nhóm'}
              </h2>
              {isOwner ? (
                <>
                  <p className={styles.hint}>
                    {trip.members.length > 1
                      ? 'Người tạo chưa rời nhóm được. Muốn rời: bấm Chuyển quyền ở một thành viên, rồi rời nhóm.'
                      : 'Nhóm chỉ còn bạn. Xoá nhóm nếu không dùng nữa.'}
                  </p>
                  <ConfirmButton
                    action={deleteTripAction.bind(null, trip.id)}
                    trigger="Xoá nhóm"
                    variant="dangerOutline"
                    title={`Xoá nhóm “${trip.name}”?`}
                    confirmLabel="Xoá nhóm"
                    busyLabel="Đang xoá…"
                  >
                    <p>
                      Nhóm, link mời và{' '}
                      {plans && plans.length > 0
                        ? `${plans.length} lịch của nhóm`
                        : 'mọi lịch đã lưu vào nhóm'}{' '}
                      sẽ bị xoá với mọi thành viên. Không khôi phục được.
                    </p>
                  </ConfirmButton>
                </>
              ) : (
                <>
                  <p className={styles.hint}>
                    Các lịch bạn đã lưu vào nhóm sẽ bị xoá. Bạn vào lại được bằng link mời còn hạn.
                  </p>
                  <ConfirmButton
                    action={leaveTripAction.bind(null, trip.id)}
                    trigger="Rời nhóm"
                    variant="dangerOutline"
                    title={`Rời nhóm “${trip.name}”?`}
                    confirmLabel="Rời nhóm"
                    busyLabel="Đang rời…"
                  >
                    <p>
                      Các lịch bạn đã lưu vào nhóm sẽ bị xoá hẳn, không khôi phục được. Lịch riêng
                      của bạn không đổi.
                    </p>
                  </ConfirmButton>
                </>
              )}
            </section>
          </aside>
        </div>
      </div>
      <InviteDialog
        link={link}
        expiresLabel={trip.invite ? vnTime(trip.invite.expiresAt) : null}
        seatsLeft={seatsLeft}
        newInvite={isOwner ? newInviteAction.bind(null, trip.id) : null}
      />
    </main>
  );
}
