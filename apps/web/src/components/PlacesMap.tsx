'use client';

import 'maplibre-gl/dist/maplibre-gl.css';
import type { ErrorEvent, Map as MapLibreMap, Marker } from 'maplibre-gl';
import { useRouter } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import { MAP_CENTER, MAP_FIT_MAX_ZOOM, MAP_STYLE_URL, MAP_ZOOM } from '@/lib/map/config';
import { focusBounds } from '@/lib/places/map';
import styles from './PlacesMap.module.css';

export type MapPoint = {
  id: string;
  name: string;
  lat: number;
  lon: number;
  label?: string;
  href?: string;
};

type MapLibre = typeof import('maplibre-gl');
type Status = 'idle' | 'ready' | 'failed';

const FIT_OPTIONS = { padding: 48, maxZoom: MAP_FIT_MAX_ZOOM, animate: false } as const;

/**
 * Bản đồ MapLibre dùng chung (Khám phá, Chi tiết địa điểm; sau này F3, F5). Trang quyết định
 * kích thước khung qua `className`. Thư viện chỉ được nạp khi khung có kích thước, nên bản đồ
 * đang bị ẩn (màn hẹp, chế độ Danh sách) không tải gì.
 *
 * `fitKey`: khung nhìn chỉ khớp lại vào các điểm khi giá trị này đổi (mặc định: khi tập điểm
 * đổi), để thêm điểm vào cuối danh sách không kéo bản đồ người dùng đang xem đi chỗ khác.
 * `compact`: bản đồ nhỏ nằm giữa trang. Ghi nguồn thu thành nút "i" (trang tự ghi nguồn bên
 * dưới) và cần hai ngón / Ctrl + cuộn để kéo, zoom, để cuộn trang không bị bản đồ giữ lại.
 */
export function PlacesMap({
  points,
  ariaLabel,
  className,
  fitKey,
  compact = false,
}: {
  points: MapPoint[];
  ariaLabel: string;
  className?: string;
  fitKey?: string;
  compact?: boolean;
}) {
  const router = useRouter();
  const containerRef = useRef<HTMLDivElement>(null);
  const libRef = useRef<MapLibre | null>(null);
  const mapRef = useRef<MapLibreMap | null>(null);
  const pointsRef = useRef(points);
  const fittedRef = useRef<string | null>(null);
  const [status, setStatus] = useState<Status>('idle');

  const pointsKey = points.map((p) => `${p.id}:${p.label ?? ''}:${p.lat},${p.lon}`).join('|');
  const fitOn = fitKey ?? pointsKey;
  const fitOnRef = useRef(fitOn);

  useEffect(() => {
    pointsRef.current = points;
    fitOnRef.current = fitOn;
  });

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    let cancelled = false;
    let started = false;

    const start = async () => {
      try {
        const lib = await import('maplibre-gl');
        if (cancelled) return;
        const bounds = focusBounds(pointsRef.current);
        const map = new lib.Map({
          container,
          style: MAP_STYLE_URL,
          ...(bounds
            ? { bounds, fitBoundsOptions: FIT_OPTIONS }
            : { center: MAP_CENTER, zoom: MAP_ZOOM }),
          attributionControl: { compact: true },
          cooperativeGestures: compact,
        });
        fittedRef.current = fitOnRef.current;
        map.addControl(new lib.NavigationControl({ showCompass: false }), 'top-right');

        let styleLoaded = false;
        map.once('style.load', () => {
          styleLoaded = true;
          if (!cancelled) setStatus('ready');
        });
        if (compact) {
          // MapLibre mở sẵn khung ghi nguồn tới lần kéo đầu; trên bản đồ 200px nó che một
          // phần ba khung. Trang chi tiết ghi nguồn ngay dưới bản đồ nên thu lại từ đầu.
          // Chờ `load`: nội dung ghi nguồn chỉ được điền khi các nguồn tile đã nạp.
          map.once('load', () => {
            container
              .querySelector('.maplibregl-ctrl-attrib.maplibregl-compact-show')
              ?.classList.remove('maplibregl-compact-show');
          });
        }
        // Chỉ style hỏng mới là lỗi chết. Một tile hay font tải lỗi thì bản đồ vẫn dùng được.
        map.on('error', (event: ErrorEvent & { sourceId?: string; tile?: unknown }) => {
          if (cancelled || styleLoaded || event.sourceId || event.tile) return;
          map.remove();
          mapRef.current = null;
          setStatus('failed');
        });
        libRef.current = lib;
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
      } else {
        mapRef.current?.resize();
      }
    });
    observer.observe(container);

    return () => {
      cancelled = true;
      observer.disconnect();
      mapRef.current?.remove();
      mapRef.current = null;
      libRef.current = null;
    };
  }, [compact]);

  useEffect(() => {
    const lib = libRef.current;
    const map = mapRef.current;
    if (status !== 'ready' || !lib || !map) return;

    const current = pointsRef.current;
    const markers: Marker[] = current.map((p) => {
      const element = pinElement(p, (href) => router.push(href));
      return new lib.Marker({ element }).setLngLat([p.lon, p.lat]).addTo(map);
    });

    if (fittedRef.current !== fitOn) {
      fittedRef.current = fitOn;
      const bounds = focusBounds(current);
      if (bounds) map.fitBounds(bounds, FIT_OPTIONS);
    }

    return () => {
      for (const m of markers) m.remove();
    };
  }, [status, pointsKey, fitOn, router]);

  return (
    <section aria-label={ariaLabel} className={className}>
      <div className={styles.frame}>
        <div ref={containerRef} className={styles.canvas} />
        {status === 'idle' && (
          <p className={styles.note} aria-live="polite">
            Đang tải bản đồ…
          </p>
        )}
        {status === 'failed' && (
          <p className={styles.error} role="status">
            Không tải được bản đồ. Trình duyệt cần bật WebGL và có kết nối tới máy chủ bản đồ.
          </p>
        )}
      </div>
    </section>
  );
}

function pinElement(point: MapPoint, navigate: (href: string) => void): HTMLElement {
  const label = point.label ? `${point.label}. ${point.name}` : point.name;
  const dot = document.createElement('span');
  dot.className = styles.dot ?? '';
  dot.textContent = point.label ?? '';

  if (!point.href) {
    const pin = document.createElement('span');
    pin.className = styles.pin ?? '';
    pin.setAttribute('role', 'img');
    pin.setAttribute('aria-label', label);
    pin.title = point.name;
    pin.append(dot);
    return pin;
  }

  const href = point.href;
  const pin = document.createElement('a');
  pin.className = styles.pin ?? '';
  pin.href = href;
  pin.setAttribute('aria-label', label);
  pin.title = point.name;
  pin.append(dot);
  pin.addEventListener('click', (event) => {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
      return;
    }
    event.preventDefault();
    navigate(href);
  });
  return pin;
}
