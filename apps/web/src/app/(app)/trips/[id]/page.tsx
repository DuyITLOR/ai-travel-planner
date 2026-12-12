import { inviteLink } from '@atp/shared';
import type { Metadata } from 'next';
import { headers } from 'next/headers';
import Link from 'next/link';
import { notFound } from 'next/navigation';
import { ApiProblem } from '@/lib/api-server';
import { TRIPS_PATH } from '@/lib/auth/routes';
import { itineraryHref } from '@/lib/itinerary/api';
import { getTrip, listTripItineraries } from '@/lib/trips/api';
import { newInviteAction, setMyCapAction, updateTripAction } from '../actions';
import { vnTime, vnd } from '../format';
import styles from '../trips.module.css';
import { CapForm, InviteBox, TripSettingsForm } from './TripForms';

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
        <div className={styles.panel}>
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
  const isOwner = me?.isOwner ?? false;
  const link = trip.invite ? inviteLink(await siteOrigin(), trip.invite.token) : null;

  return (
    <main className={styles.page}>
      <div className={styles.panel}>
        <header className={styles.intro}>
          <span className={styles.eyebrow}>
            <Link href={TRIPS_PATH}>Nhóm đi chơi</Link>
          </span>
          <h1 className={styles.title}>{trip.name}</h1>
        </header>

        <dl className={styles.stats}>
          <div className={styles.stat}>
            <dt>Tổng ngân sách</dt>
            <dd>{vnd(trip.budgetVnd)}</dd>
          </div>
          <div className={styles.stat}>
            <dt>Mức chi thấp nhất</dt>
            <dd>{trip.lowestCapVnd === null ? 'Chưa ai đặt' : vnd(trip.lowestCapVnd)}</dd>
          </div>
          <div className={styles.stat}>
            <dt>Thành viên</dt>
            <dd>{trip.members.length} / 8</dd>
          </div>
        </dl>

        <section className={styles.section} aria-labelledby="members">
          <h2 id="members" className={styles.sectionTitle}>
            Thành viên
          </h2>
          <p className={styles.hint}>
            Lịch trình của nhóm không vượt tổng ngân sách, và mỗi người không phải chi quá mức thấp
            nhất ở trên.
          </p>
          <ul className={styles.list}>
            {trip.members.map((m) => (
              <li key={m.userId} className={styles.member}>
                <span className={styles.memberName}>
                  {m.displayName}
                  {m.isOwner ? <span className={styles.badge}>Người tạo</span> : null}
                  {m.isMe ? <span className={styles.badge}>Bạn</span> : null}
                </span>
                <span className={styles.cap}>
                  {m.capVnd === null ? 'Chưa đặt mức chi' : `Tối đa ${vnd(m.capVnd)}`}
                </span>
              </li>
            ))}
          </ul>
        </section>

        <section className={styles.section} aria-labelledby="plans-title">
          <h2 id="plans-title" className={styles.sectionTitle}>
            Lịch trình của nhóm
          </h2>
          <p className={styles.hint}>
            Lịch chỉ hiện ở đây sau khi một thành viên bấm Lưu và chọn nhóm này; server kiểm tra lại
            với tổng ngân sách và mức chi thấp nhất của nhóm trước khi lưu.
          </p>
          {plans === null ? (
            <p role="alert" className={styles.alert}>
              Chưa tải được lịch của nhóm. Tải lại trang sau ít phút.
            </p>
          ) : plans.length === 0 ? (
            <p className={styles.hint}>Nhóm chưa có lịch nào.</p>
          ) : (
            <ul className={styles.list}>
              {plans.map((p) => (
                <li key={p.id}>
                  <Link href={itineraryHref(p.id)} className={styles.tripLink}>
                    <span className={styles.tripName}>{p.title}</span>
                    <span className={styles.tripMeta}>
                      {p.day}
                      {p.dayCount > 1 ? ` · ${p.dayCount} ngày` : ''} · {p.start}–{p.end} ·{' '}
                      {p.stopCount} điểm
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
          <p>
            <Link
              href={`/itinerary?trip=${encodeURIComponent(trip.id)}`}
              className={`${styles.submit} ${styles.submitLink}`}
            >
              Lập lịch cho nhóm
            </Link>
          </p>
        </section>

        <section className={styles.section} aria-labelledby="my-cap-title">
          <h2 id="my-cap-title" className={styles.sectionTitle}>
            Mức chi của bạn
          </h2>
          <CapForm action={setMyCapAction.bind(null, trip.id)} capVnd={me?.capVnd ?? null} />
        </section>

        <section className={styles.section} aria-labelledby="invite-title">
          <h2 id="invite-title" className={styles.sectionTitle}>
            Mời bạn bè
          </h2>
          <InviteBox
            link={link}
            expiresLabel={trip.invite ? vnTime(trip.invite.expiresAt) : null}
            newInvite={isOwner ? newInviteAction.bind(null, trip.id) : null}
          />
        </section>

        {isOwner ? (
          <section className={styles.section} aria-labelledby="settings-title">
            <h2 id="settings-title" className={styles.sectionTitle}>
              Tên và tổng ngân sách
            </h2>
            <p className={styles.hint}>Chỉ bạn (người tạo nhóm) đổi được phần này.</p>
            <TripSettingsForm
              action={updateTripAction.bind(null, trip.id)}
              name={trip.name}
              budgetVnd={trip.budgetVnd}
            />
          </section>
        ) : null}
      </div>
    </main>
  );
}
