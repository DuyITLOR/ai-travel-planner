'use client';

import 'maplibre-gl/dist/maplibre-gl.css';
import type { GeoJSONSource, LngLatBoundsLike, Map as MapLibreMap, Marker } from 'maplibre-gl';
import { useEffect, useId, useRef, useState } from 'react';
import { PauseIcon } from '@/components/icons/PauseIcon';
import { PlayIcon } from '@/components/icons/PlayIcon';
import { LABEL_FONT_FALLBACK, MAP_DARK_STYLE_URL } from '@/lib/map/config';
import {
  arcPath,
  distanceKm,
  distanceLabel,
  journeyAt,
  legColor,
  type JourneyFrame,
  type LonLat,
  partialPath,
} from '@/lib/notebook/journey';
import { spreadDuplicates } from '@/lib/places/spread';
import styles from './journey.module.css';

export type JourneyStop = {
  id: string;
  name: string;
  district: string;
  lat: number;
  lon: number;
  /** Ngày check-in; không có khi xem hành trình người khác chia sẻ. */
  visitedLabel?: string;
};

type SourceData = Parameters<GeoJSONSource['setData']>[0];
type Status = 'loading' | 'ready' | 'failed';

const TRAIL = 'journey-trail';
const ACTIVE = 'journey-active';
const STOPS = 'journey-stops';
const HEAD = 'journey-head';
const MAX_ZOOM = 15;
const CAMERA_MS = 1100;
const START: JourneyFrame = { reached: 0, progress: null, done: false };

/**
 * Nút "Xem lại hành trình" và hộp thoại toàn màn hình phát lại các nơi đã check-in. `traveller`: tên
 * người chia sẻ khi xem ở Cộng đồng; bỏ trống là hành trình của chính người xem.
 */
export function JourneyReplay({ stops, traveller }: { stops: JourneyStop[]; traveller?: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" className={styles.openButton} onClick={() => setOpen(true)}>
        <PlayIcon size={18} />
        Xem lại hành trình
      </button>
      {open && <JourneyDialog stops={stops} traveller={traveller} onClose={() => setOpen(false)} />}
    </>
  );
}

/**
 * Bản đồ tối, nét sáng chạy lần lượt qua `stops` (nơi check-in sớm nhất trước). Sổ chỉ biết nơi và
 * thời điểm check-in, không biết đường đã đi, nên nối bằng đường cong và ghi km đường chim bay.
 */
function JourneyDialog({
  stops,
  traveller,
  onClose,
}: {
  stops: JourneyStop[];
  traveller: string | undefined;
  onClose: () => void;
}) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MapLibreMap | null>(null);
  const markerRef = useRef<Marker | null>(null);
  const elapsedRef = useRef(0);
  const titleId = useId();
  const [status, setStatus] = useState<Status>('loading');
  const [playing, setPlaying] = useState(true);
  const [frame, setFrame] = useState<JourneyFrame>(START);

  // Lấy một lần lúc mở: trang tải lại dữ liệu giữa chừng không làm hành trình đang phát nhảy.
  const [{ points, legs }] = useState(() => buildJourney(stops));

  useEffect(() => {
    const dialog = dialogRef.current;
    if (dialog && !dialog.open) dialog.showModal();
  }, []);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    let cancelled = false;
    void (async () => {
      try {
        const lib = await import('maplibre-gl');
        if (cancelled) return;
        const map = new lib.Map({
          container,
          style: MAP_DARK_STYLE_URL,
          bounds: boundsOf(points.map((p): LonLat => [p.lon, p.lat])),
          fitBoundsOptions: { padding: paddingOf(container), maxZoom: MAX_ZOOM },
          attributionControl: { compact: true },
          dragRotate: false,
          pitchWithRotate: false,
        });
        mapRef.current = map;
        map.touchZoomRotate.disableRotation();
        map.keyboard.disableRotation();
        let styleLoaded = false;
        map.once('style.load', () => {
          styleLoaded = true;
          if (cancelled) return;
          addJourneyLayers(map, container);
          const label = document.createElement('div');
          label.className = styles.marker ?? '';
          markerRef.current = new lib.Marker({
            element: label,
            anchor: 'bottom',
            offset: [0, -16],
          });
          setStatus('ready');
        });
        // Chỉ style hỏng mới là lỗi chết; một tile tải lỗi thì bản đồ vẫn dùng được.
        map.on('error', (event: { sourceId?: string; tile?: unknown }) => {
          if (cancelled || styleLoaded || event.sourceId || event.tile) return;
          setStatus('failed');
        });
      } catch {
        if (!cancelled) setStatus('failed');
      }
    })();
    return () => {
      cancelled = true;
      markerRef.current?.remove();
      markerRef.current = null;
      mapRef.current?.remove();
      mapRef.current = null;
    };
  }, [points]);

  // Vòng phát: vẽ thẳng lên bản đồ mỗi khung hình, chỉ báo React khi sang nơi hay chặng khác.
  useEffect(() => {
    const map = mapRef.current;
    if (status !== 'ready' || !map || !playing) return;
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    let request = 0;
    let last: number | null = null;
    let shown = '';

    const tick = (now: number) => {
      // Tab bị ẩn thì rAF ngừng; chặn bước nhảy lớn khi quay lại.
      elapsedRef.current += last === null ? 0 : Math.min(now - last, 100);
      last = now;
      const next = journeyAt(elapsedRef.current, points.length);
      const leg = legs[next.reached];
      if (leg && next.progress !== null) {
        const drawn = partialPath(leg.path, reduce ? 1 : next.progress);
        setLine(map, ACTIVE, [drawn], next.reached);
        setPoint(map, drawn.at(-1), legColor(next.reached));
      }
      const key = `${next.reached}:${next.progress !== null}:${next.done}`;
      if (key !== shown) {
        shown = key;
        setFrame(next);
      }
      if (next.done) setPlaying(false);
      else request = requestAnimationFrame(tick);
    };
    request = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(request);
  }, [status, playing, points, legs]);

  const { reached, done } = frame;
  const travelling = frame.progress !== null;

  // Những gì chỉ đổi khi sang nơi hay chặng khác: vệt đã đi, tên các nơi, nhãn và camera.
  useEffect(() => {
    const map = mapRef.current;
    const marker = markerRef.current;
    const stop = points[reached];
    if (status !== 'ready' || !map || !marker || !stop) return;
    setLine(
      map,
      TRAIL,
      legs.slice(0, reached).map((l) => l.path),
    );
    map.getSource<GeoJSONSource>(STOPS)?.setData({
      type: 'FeatureCollection',
      features: points.slice(0, reached + 1).map((p, i) => ({
        type: 'Feature',
        geometry: { type: 'Point', coordinates: [p.lon, p.lat] },
        // Nơi đang dừng đã có nhãn lớn, không ghi tên hai lần.
        properties: { name: i === reached && !travelling && !done ? '' : p.name },
      })),
    });
    const padding = paddingOf(map.getContainer());
    if (travelling) {
      marker.remove();
      const leg = legs[reached];
      if (leg) {
        map.fitBounds(boundsOf(leg.path), { padding, maxZoom: MAX_ZOOM, duration: CAMERA_MS });
      }
      return;
    }
    setLine(map, ACTIVE, []);
    setPoint(map, [stop.lon, stop.lat], legColor(reached - 1));
    if (done) {
      // Toàn cảnh: nơi cuối cũng dùng nhãn thường, để tên các nơi tự tránh nhau.
      marker.remove();
      map.fitBounds(boundsOf([...legs.flatMap((l) => l.path)]), {
        padding,
        maxZoom: MAX_ZOOM,
        duration: CAMERA_MS,
      });
      return;
    }
    marker.getElement().textContent = stop.name;
    marker.setLngLat([stop.lon, stop.lat]).addTo(map);
  }, [status, reached, travelling, done, points, legs]);

  function toggle() {
    if (done) {
      elapsedRef.current = 0;
      setFrame(START);
    }
    setPlaying(!playing);
  }

  const travelled = legs.slice(0, reached).reduce((sum, leg) => sum + leg.km, 0);
  const target = points[travelling ? reached + 1 : reached];
  const legKm = legs[travelling ? reached : reached - 1]?.km;

  return (
    <dialog ref={dialogRef} className={styles.dialog} aria-labelledby={titleId} onClose={onClose}>
      <div ref={containerRef} className={styles.canvas} />

      <header className={styles.head}>
        <h2 id={titleId} className={styles.title}>
          Hành trình của {traveller ?? 'bạn'}
        </h2>
        <button
          type="button"
          className={styles.close}
          aria-label="Đóng"
          onClick={() => dialogRef.current?.close()}
        >
          ×
        </button>
      </header>

      {status !== 'ready' && (
        <p className={styles.message} role="status">
          {status === 'loading'
            ? 'Đang tải bản đồ…'
            : 'Không tải được bản đồ. Trình duyệt cần bật WebGL và có kết nối tới máy chủ bản đồ.'}
        </p>
      )}

      {status === 'ready' && target && (
        <footer className={styles.panel}>
          <div className={styles.now} aria-live="polite">
            {done ? (
              <>
                <strong className={styles.place}>
                  {traveller ?? 'Bạn'} đã ghé {points.length} nơi
                </strong>
                <span className={styles.meta}>
                  Từ {points[0]?.visitedLabel ?? points[0]?.name} đến{' '}
                  {target.visitedLabel ?? target.name}
                </span>
              </>
            ) : (
              <>
                <strong className={styles.place}>{target.name}</strong>
                <span className={styles.meta}>
                  {target.district}
                  {target.visitedLabel && ` · Check-in ${target.visitedLabel}`}
                </span>
              </>
            )}
          </div>
          <div className={styles.distance}>
            <strong className={styles.km}>
              {done || legKm === undefined ? distanceLabel(travelled) : `+${distanceLabel(legKm)}`}
            </strong>
            <span className={styles.meta}>
              {done || legKm === undefined
                ? 'tổng đường chim bay'
                : `đường chim bay · tổng ${distanceLabel(travelled)}`}
            </span>
          </div>
          <button type="button" className={styles.playButton} onClick={toggle}>
            {playing ? <PauseIcon size={18} /> : <PlayIcon size={18} />}
            {playing ? 'Tạm dừng' : done ? 'Xem lại' : 'Phát tiếp'}
          </button>
          <div className={styles.track} aria-hidden="true">
            <span style={{ width: `${(reached * 100) / Math.max(1, legs.length)}%` }} />
          </div>
        </footer>
      )}
    </dialog>
  );
}

/** Vị trí ghim (điểm trùng toạ độ xếp lệch nhau) và từng chặng; km tính từ toạ độ thật. */
function buildJourney(stops: JourneyStop[]) {
  const points = spreadDuplicates(stops);
  const legs = points.slice(1).map((to, i) => ({
    path: arcPath(points[i]!, to),
    km: distanceKm(stops[i]!, stops[i + 1]!),
  }));
  return { points, legs };
}

function boundsOf(path: LonLat[]): LngLatBoundsLike {
  const lons = path.map((p) => p[0]);
  const lats = path.map((p) => p[1]);
  return [
    [Math.min(...lons), Math.min(...lats)],
    [Math.max(...lons), Math.max(...lats)],
  ];
}

/** Chừa chỗ cho tiêu đề và bảng dưới; tính theo khung để màn thấp vẫn còn chỗ cho bản đồ. */
function paddingOf(container: HTMLElement) {
  const { clientWidth: width, clientHeight: height } = container;
  return {
    top: Math.min(120, height * 0.2),
    bottom: Math.min(210, height * 0.35),
    left: Math.min(120, width * 0.24),
    right: Math.min(120, width * 0.24),
  };
}

/** `firstLeg`: thứ tự chặng của đường đầu tiên trong `paths`, để tô đúng màu. */
function lines(paths: LonLat[][], firstLeg = 0): SourceData {
  return {
    type: 'FeatureCollection',
    features: paths
      .map((coordinates, i) => ({ coordinates, color: legColor(firstLeg + i) }))
      .filter(({ coordinates }) => coordinates.length > 1)
      .map(({ coordinates, color }) => ({
        type: 'Feature',
        geometry: { type: 'LineString', coordinates },
        properties: { color },
      })),
  };
}

function setLine(map: MapLibreMap, source: string, paths: LonLat[][], firstLeg = 0) {
  map.getSource<GeoJSONSource>(source)?.setData(lines(paths, firstLeg));
}

function setPoint(map: MapLibreMap, at: LonLat | undefined, color: string) {
  if (!at) return;
  map.getSource<GeoJSONSource>(HEAD)?.setData({
    type: 'Feature',
    geometry: { type: 'Point', coordinates: at },
    properties: { color },
  });
}

/** Nhuộm nền sang xanh đêm, rồi thêm vệt đã đi, nét đang chạy (kèm quầng sáng) và các nơi. */
function addJourneyLayers(map: MapLibreMap, container: HTMLElement) {
  const css = getComputedStyle(container);
  const color = (name: string) => css.getPropertyValue(name).trim();
  if (map.getLayer('background')) {
    map.setPaintProperty('background', 'background-color', color('--journey-land'));
  }
  if (map.getLayer('water')) map.setPaintProperty('water', 'fill-color', color('--journey-water'));

  // Nhà, tên đường và mũi tên một chiều làm rối nét hành trình.
  for (const layer of map.getStyle().layers) {
    const from = 'source-layer' in layer ? layer['source-layer'] : undefined;
    const clutter =
      from === 'building' ||
      from === 'transportation_name' ||
      (from === 'transportation' && layer.type === 'symbol');
    if (clutter) map.setLayoutProperty(layer.id, 'visibility', 'none');
  }

  for (const id of [TRAIL, ACTIVE, STOPS, HEAD]) {
    map.addSource(id, { type: 'geojson', data: lines([]) });
  }
  const round = { 'line-join': 'round', 'line-cap': 'round' } as const;
  map.addLayer({
    id: TRAIL,
    type: 'line',
    source: TRAIL,
    layout: round,
    paint: { 'line-color': ['get', 'color'], 'line-width': 2.5, 'line-opacity': 0.85 },
  });
  map.addLayer({
    id: 'journey-glow',
    type: 'line',
    source: ACTIVE,
    layout: round,
    paint: {
      'line-color': ['get', 'color'],
      'line-width': 14,
      'line-blur': 12,
      'line-opacity': 0.6,
    },
  });
  map.addLayer({
    id: ACTIVE,
    type: 'line',
    source: ACTIVE,
    layout: round,
    paint: { 'line-color': ['get', 'color'], 'line-width': 4 },
  });
  map.addLayer({
    id: STOPS,
    type: 'circle',
    source: STOPS,
    paint: { 'circle-color': color('--journey-ink'), 'circle-radius': 4 },
  });
  map.addLayer({
    id: 'journey-names',
    type: 'symbol',
    source: STOPS,
    layout: {
      'text-field': ['get', 'name'],
      'text-font': LABEL_FONT_FALLBACK,
      'text-size': 13,
      'text-variable-anchor': ['left', 'right', 'top', 'bottom'],
      'text-radial-offset': 0.8,
      'text-max-width': 10,
    },
    paint: {
      'text-color': color('--journey-ink'),
      'text-halo-color': color('--journey-water'),
      'text-halo-width': 1.5,
    },
  });
  map.addLayer({
    id: 'journey-head-halo',
    type: 'circle',
    source: HEAD,
    paint: {
      'circle-color': ['get', 'color'],
      'circle-opacity': 0.3,
      'circle-radius': 16,
    },
  });
  map.addLayer({
    id: HEAD,
    type: 'circle',
    source: HEAD,
    paint: {
      'circle-color': ['get', 'color'],
      'circle-radius': 6,
      'circle-stroke-width': 2,
      'circle-stroke-color': color('--journey-ink'),
    },
  });
}
