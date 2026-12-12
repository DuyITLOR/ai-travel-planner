'use client';

import 'maplibre-gl/dist/maplibre-gl.css';
import type { GeoJSONSource, Map as MapLibreMap, Marker } from 'maplibre-gl';
import { useEffect, useRef, useState } from 'react';
import { weekdayName } from '@/lib/itinerary/request';
import { type RouteDay, type RoutePoint, routeBounds } from '@/lib/itinerary/route';
import { MAP_CENTER, MAP_FIT_MAX_ZOOM, MAP_STYLE_URL, MAP_ZOOM } from '@/lib/map/config';
import styles from './itinerary.module.css';

type Status = 'idle' | 'ready' | 'failed';
type LineData = Parameters<GeoJSONSource['setData']>[0];

const LINE_SOURCE = 'route-line';
const FIT_OPTIONS = { padding: 56, maxZoom: MAP_FIT_MAX_ZOOM } as const;

/**
 * Bản đồ lộ trình trong ngày: ghim đánh số theo thứ tự đi, nối bằng đường thẳng (api không trả
 * hình dạng đường đi). Chuyến nhiều ngày có hàng nút chọn ngày; `initialDay` là ngày mở sẵn.
 * Thư viện chỉ nạp khi khung có kích thước, như `PlacesMap`.
 */
export function RouteMap({ days, initialDay = 0 }: { days: RouteDay[]; initialDay?: number }) {
  const [active, setActive] = useState(() => Math.min(Math.max(initialDay, 0), days.length - 1));
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MapLibreMap | null>(null);
  const libRef = useRef<typeof import('maplibre-gl') | null>(null);
  const markersRef = useRef<Marker[]>([]);
  const [status, setStatus] = useState<Status>('idle');

  // Ngày đang mở ra ngoài khoảng khi danh sách ngày đổi (vd. vừa chốt thêm một ngày).
  const index = Math.min(active, days.length - 1);
  const current = days[index];
  const points = current?.points ?? [];
  const pointsRef = useRef(points);
  const pointsKey = points.map((p) => `${p.order}:${p.placeId}`).join('|');

  useEffect(() => {
    pointsRef.current = points;
  });

  useEffect(() => {
    setActive(Math.min(Math.max(initialDay, 0), days.length - 1));
  }, [initialDay, days.length]);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    let cancelled = false;
    let started = false;

    const start = async () => {
      try {
        const lib = await import('maplibre-gl');
        if (cancelled) return;
        libRef.current = lib;
        const bounds = routeBounds(pointsRef.current);
        const map = new lib.Map({
          container,
          style: MAP_STYLE_URL,
          ...(bounds
            ? { bounds, fitBoundsOptions: { ...FIT_OPTIONS, animate: false } }
            : { center: MAP_CENTER, zoom: MAP_ZOOM }),
          attributionControl: { compact: true },
          cooperativeGestures: true,
          dragRotate: false,
          pitchWithRotate: false,
        });
        map.touchZoomRotate.disableRotation();
        map.keyboard.disableRotation();
        map.addControl(new lib.NavigationControl({ showCompass: false }), 'top-right');

        let styleLoaded = false;
        map.once('style.load', () => {
          styleLoaded = true;
          if (cancelled) return;
          const css = getComputedStyle(container);
          map.addSource(LINE_SOURCE, { type: 'geojson', data: lineData([]) });
          map.addLayer({
            id: 'route-casing',
            type: 'line',
            source: LINE_SOURCE,
            layout: { 'line-join': 'round', 'line-cap': 'round' },
            paint: { 'line-color': css.getPropertyValue('--route-casing').trim(), 'line-width': 7 },
          });
          map.addLayer({
            id: 'route',
            type: 'line',
            source: LINE_SOURCE,
            layout: { 'line-join': 'round', 'line-cap': 'round' },
            paint: {
              'line-color': css.getPropertyValue('--route-line').trim(),
              'line-width': 3.5,
              'line-dasharray': [2, 1.5],
            },
          });
          setStatus('ready');
        });
        // Chỉ style hỏng mới là lỗi chết; một tile tải lỗi thì bản đồ vẫn dùng được.
        map.on('error', (event: { sourceId?: string; tile?: unknown }) => {
          if (cancelled || styleLoaded || event.sourceId || event.tile) return;
          map.remove();
          mapRef.current = null;
          setStatus('failed');
        });
        mapRef.current = map;
      } catch {
        if (!cancelled) setStatus('failed');
      }
    };

    const observer = new ResizeObserver(([entry]) => {
      if (!entry || entry.contentRect.width === 0 || entry.contentRect.height === 0) return;
      if (!started) {
        started = true;
        void start();
        return;
      }
      mapRef.current?.resize();
    });
    observer.observe(container);

    return () => {
      cancelled = true;
      observer.disconnect();
      for (const m of markersRef.current) m.remove();
      markersRef.current = [];
      mapRef.current?.remove();
      mapRef.current = null;
    };
  }, []);

  // Vẽ lại đường và ghim khi đổi ngày (hay lịch đổi), rồi khớp khung vào các điểm.
  useEffect(() => {
    const map = mapRef.current;
    const lib = libRef.current;
    if (status !== 'ready' || !map || !lib) return;
    const pts = pointsRef.current;
    map.getSource<GeoJSONSource>(LINE_SOURCE)?.setData(lineData(pts));
    for (const m of markersRef.current) m.remove();
    markersRef.current = pts.map((p) =>
      new lib.Marker({ element: pinElement(p) }).setLngLat([p.lon, p.lat]).addTo(map),
    );
    const bounds = routeBounds(pts);
    if (bounds) map.fitBounds(bounds, FIT_OPTIONS);
  }, [status, pointsKey]);

  const multi = days.length > 1;

  return (
    <section className={styles.routeMap} aria-label="Bản đồ lộ trình">
      {multi && (
        <div className={styles.routeDays} role="group" aria-label="Chọn ngày xem lộ trình">
          {days.map((d, i) => (
            <button
              key={d.day}
              type="button"
              className={styles.routeDay}
              aria-pressed={i === index}
              onClick={() => setActive(i)}
            >
              Ngày {i + 1}
              <small>
                {weekdayName(d.day) ?? ''} {d.day.slice(8, 10)}/{d.day.slice(5, 7)}
              </small>
            </button>
          ))}
        </div>
      )}
      <div className={styles.routeFrame}>
        <div ref={containerRef} className={styles.routeCanvas} />
        {status === 'idle' && (
          <p className={styles.routeNote} aria-live="polite">
            Đang tải bản đồ…
          </p>
        )}
        {status === 'failed' && (
          <p className={styles.routeNote} role="status">
            Không tải được bản đồ. Trình duyệt cần bật WebGL và có kết nối tới máy chủ bản đồ.
          </p>
        )}
        {status === 'ready' && points.length === 0 && (
          <p className={styles.routeNote} role="status">
            Ngày này chưa có điểm nào để vẽ lộ trình.
          </p>
        )}
      </div>
      <p className={styles.routeCaption}>
        Đường nối thẳng theo thứ tự đi, không phải đường xe chạy thật.
        {current && current.missing > 0 && ` ${current.missing} điểm thiếu toạ độ nên không hiện.`}
      </p>
    </section>
  );
}

function lineData(points: RoutePoint[]): LineData {
  return {
    type: 'FeatureCollection',
    features:
      points.length < 2
        ? []
        : [
            {
              type: 'Feature',
              geometry: { type: 'LineString', coordinates: points.map((p) => [p.lon, p.lat]) },
              properties: {},
            },
          ],
  };
}

/** Ghim tròn có số thứ tự; tên và giờ hiện khi rê chuột. Thông tin đầy đủ nằm ở danh sách lịch. */
function pinElement(point: RoutePoint): HTMLElement {
  const pin = document.createElement('div');
  pin.className = styles.routePin ?? '';
  pin.textContent = String(point.order);
  pin.title = `${point.order}. ${point.name} · ${point.start}–${point.end}`;
  pin.setAttribute('aria-hidden', 'true');
  return pin;
}
