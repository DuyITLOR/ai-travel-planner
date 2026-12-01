'use client';

import 'maplibre-gl/dist/maplibre-gl.css';
import type {
  ErrorEvent,
  ExpressionSpecification,
  GeoJSONSource,
  Map as MapLibreMap,
  Popup,
} from 'maplibre-gl';
import { useRouter } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import {
  LABEL_FONT_FALLBACK,
  LABEL_MIN_ZOOM,
  MAP_CENTER,
  MAP_FIT_MAX_ZOOM,
  MAP_STYLE_URL,
  MAP_ZOOM,
} from '@/lib/map/config';
import { focusBounds, type Bounds } from '@/lib/places/map';
import { spreadDuplicates } from '@/lib/places/spread';
import styles from './PlacesMap.module.css';

export type MapPoint = {
  id: string;
  name: string;
  lat: number;
  lon: number;
  /** Có `href` thì bấm ghim mở popup tóm tắt, trong popup có nút sang trang của điểm. */
  href?: string;
  /** Các dòng tóm tắt trong popup (loại, quận, giờ mở, giá). */
  details?: string[];
};

type MapLibre = typeof import('maplibre-gl');
type Status = 'idle' | 'ready' | 'failed';
type LngLat = [number, number];
type SourceData = Parameters<GeoJSONSource['setData']>[0];

const FIT_OPTIONS = { padding: 48, maxZoom: MAP_FIT_MAX_ZOOM, animate: false } as const;
const SOURCE = 'places';
const POINT_LAYER = 'point';
/** Tên điểm cạnh ghim khi zoom gần; bấm vào tên cũng mở popup như bấm ghim. */
const LABEL_LAYER = 'point-label';
/** Bản sao của ghim đang được rê chuột, vẽ to và đậm hơn; lọc theo id lúc rê. */
const POINT_HOVER_LAYER = 'point-hover';
/** Nguồn riêng chỉ chứa điểm đang được tô sáng, vẽ trên cùng. */
const HIGHLIGHT_SOURCE = 'places-highlight';
/** Không lọc id nào: layer rê chuột trống khi không rê ghim nào. */
const NO_HOVER: ExpressionSpecification = ['==', ['get', 'id'], ''];
/** Zoom tối thiểu khi bay tới một điểm được chọn từ ô tìm: đủ gần để thấy đường phố. */
const FOCUS_MIN_ZOOM = 16;

/**
 * Bản đồ MapLibre dùng chung (Khám phá, Chi tiết địa điểm; sau này F3, F5). Trang quyết định
 * kích thước khung qua `className`. Thư viện chỉ được nạp khi khung có kích thước, nên bản đồ
 * đang bị ẩn (màn hẹp, chế độ Danh sách) không tải gì.
 *
 * Ghim vẽ trên canvas từ một nguồn GeoJSON, như Google Maps: zoom xa mỗi điểm là một chấm nhỏ,
 * zoom gần chấm to dần và tên điểm hiện bên cạnh (tên đè nhau thì MapLibre tự ẩn bớt). Không gom nhóm.
 * `fitKey`: khung nhìn chỉ khớp lại vào các điểm khi giá trị này đổi (mặc định: khi tập điểm
 * đổi). `onAreaChange`: khung đang xem sau mỗi lần kéo, zoom; `null` khi bản đồ bị ẩn.
 * `highlightId`: điểm được tô sáng, vẽ đè lên trên mọi ghim.
 * `focus`: mở popup của điểm `id` rồi bay tới nó; mỗi `seq` mới làm lại một lần, kể cả cùng điểm.
 * `compact`: bản đồ nhỏ nằm giữa trang. Ghi nguồn thu thành nút "i" (trang tự
 * ghi nguồn bên dưới) và cần hai ngón / Ctrl + cuộn để kéo, zoom.
 */
export function PlacesMap({
  points,
  ariaLabel,
  className,
  fitKey,
  compact = false,
  onAreaChange,
  highlightId,
  focus,
}: {
  points: MapPoint[];
  ariaLabel: string;
  className?: string;
  fitKey?: string;
  compact?: boolean;
  onAreaChange?: (area: Bounds | null) => void;
  highlightId?: string | null;
  focus?: { id: string; seq: number } | null;
}) {
  const router = useRouter();
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MapLibreMap | null>(null);
  const pointsRef = useRef(spreadDuplicates(points));
  const routerRef = useRef(router);
  const onAreaChangeRef = useRef(onAreaChange);
  const fittedRef = useRef<string | null>(null);
  const popupRef = useRef<Popup | null>(null);
  // Khung báo lần trước: `resize()` cũng phát `moveend`; khung không đổi thì không báo lại, để
  // danh sách không bị đưa về trang đầu ("Xem thêm") vô cớ.
  const lastAreaRef = useRef<string | null>(null);
  /** Mở popup của một điểm (dùng chung cho bấm ghim và `focus`); trả về điểm đã mở. */
  const openPointRef = useRef<((id: unknown, force: boolean) => MapPoint | undefined) | null>(null);
  const focusRef = useRef(focus);
  const [status, setStatus] = useState<Status>('idle');

  const pointsKey = points.map((p) => `${p.id}:${p.lat},${p.lon}`).join('|');
  const fitOn = fitKey ?? pointsKey;
  const fitOnRef = useRef(fitOn);

  useEffect(() => {
    // Điểm trùng toạ độ được xếp lệch nhau; mọi thứ trên bản đồ (ghim, popup, tô sáng) dùng vị trí đã xếp.
    pointsRef.current = spreadDuplicates(points);
    fitOnRef.current = fitOn;
    routerRef.current = router;
    onAreaChangeRef.current = onAreaChange;
    focusRef.current = focus;
  });

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    let cancelled = false;
    let started = false;
    let hidden = false;

    const reportArea = (map: MapLibreMap) => {
      if (cancelled || hidden) return;
      const b = map.getBounds();
      const area: Bounds = [
        [b.getWest(), b.getSouth()],
        [b.getEast(), b.getNorth()],
      ];
      const key = area.flat().join(',');
      if (key === lastAreaRef.current) return;
      lastAreaRef.current = key;
      onAreaChangeRef.current?.(area);
    };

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
          // Không xoay: danh sách lọc theo khung chữ nhật của bản đồ, xoay thì khung đó rộng hơn
          // phần đang thấy.
          dragRotate: false,
          pitchWithRotate: false,
        });
        map.touchZoomRotate.disableRotation();
        map.keyboard.disableRotation();
        fittedRef.current = fitOnRef.current;
        map.addControl(new lib.NavigationControl({ showCompass: false }), 'top-right');

        let styleLoaded = false;
        map.once('style.load', () => {
          styleLoaded = true;
          if (cancelled) return;
          addPlacesLayers(map, container);
          bindHandlers(lib, map);
          setStatus('ready');
        });
        map.once('load', () => {
          if (compact) {
            // MapLibre mở sẵn khung ghi nguồn tới lần kéo đầu; trên bản đồ 200px nó che một
            // phần ba khung. Trang chi tiết ghi nguồn ngay dưới bản đồ nên thu lại từ đầu.
            // Chờ `load`: nội dung ghi nguồn chỉ được điền khi các nguồn tile đã nạp.
            container
              .querySelector('.maplibregl-ctrl-attrib.maplibregl-compact-show')
              ?.classList.remove('maplibregl-compact-show');
          }
          reportArea(map);
        });
        map.on('moveend', () => reportArea(map));
        // Chỉ style hỏng mới là lỗi chết. Một tile hay font tải lỗi thì bản đồ vẫn dùng được.
        map.on('error', (event: ErrorEvent & { sourceId?: string; tile?: unknown }) => {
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

    const bindHandlers = (lib: MapLibre, map: MapLibreMap) => {
      const navigate = (href: string) => routerRef.current.push(href);
      // Một popup dùng chung: mở ghim khác thì popup dời sang ghim đó.
      // `closeOnClick: false`: popup tự đóng theo click của bản đồ thì cú bấm sang ghim khác
      // vừa mở popup mới đã đóng nó luôn (MapLibre gọi các listener của cùng một click).
      const popup: Popup = new lib.Popup({
        offset: 14,
        maxWidth: '280px',
        className: styles.popup ?? '',
        closeOnClick: false,
      });
      popupRef.current = popup;
      let openKey: string | null = null;
      popup.on('close', () => {
        openKey = null;
      });
      map.on('click', (event) => {
        const hit = map.queryRenderedFeatures(event.point, {
          layers: [POINT_LAYER, LABEL_LAYER],
        });
        if (hit.length === 0) popup.remove();
      });

      // Bấm lại ghim đang mở thì đóng popup; `force` (chọn từ ô tìm) thì luôn mở.
      const showPopup = (key: string, at: LngLat, content: HTMLElement, force = false) => {
        if (popup.isOpen()) {
          const same = openKey === key;
          popup.remove();
          if (same && !force) return;
        }
        popup.setLngLat(at).setDOMContent(content).addTo(map);
        openKey = key;
        popup.getElement().addEventListener('keydown', (event) => {
          if (event.key !== 'Escape') return;
          popup.remove();
          map.getCanvas().focus();
        });
      };

      const findPoint = (id: unknown) =>
        typeof id === 'string' ? pointsRef.current.find((p) => p.id === id) : undefined;

      const openPoint = (id: unknown, force: boolean) => {
        const point = findPoint(id);
        if (!point?.href) return undefined;
        showPopup(
          `point:${point.id}`,
          [point.lon, point.lat],
          popupContent(point, navigate),
          force,
        );
        return point;
      };
      openPointRef.current = openPoint;

      for (const layer of [POINT_LAYER, LABEL_LAYER]) {
        map.on('click', layer, (event) => {
          openPoint(event.features?.[0]?.properties['id'], false);
        });
      }

      map.on('mousemove', POINT_LAYER, (event) => {
        const point = findPoint(event.features?.[0]?.properties['id']);
        if (!point?.href) return;
        map.getCanvas().style.cursor = 'pointer';
        map.setFilter(POINT_HOVER_LAYER, ['==', ['get', 'id'], point.id]);
      });
      map.on('mouseleave', POINT_LAYER, () => {
        map.getCanvas().style.cursor = '';
        map.setFilter(POINT_HOVER_LAYER, NO_HOVER);
      });
    };

    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      if (entry.contentRect.width === 0 || entry.contentRect.height === 0) {
        if (!hidden && started) onAreaChangeRef.current?.(null);
        hidden = true;
        return;
      }
      const wasHidden = hidden;
      hidden = false;
      if (!started) {
        started = true;
        void start();
        return;
      }
      const map = mapRef.current;
      if (!map) return;
      map.resize();
      if (wasHidden) reportArea(map);
    });
    observer.observe(container);

    return () => {
      cancelled = true;
      observer.disconnect();
      popupRef.current = null;
      openPointRef.current = null;
      mapRef.current?.remove();
      mapRef.current = null;
    };
  }, [compact]);

  useEffect(() => {
    const map = mapRef.current;
    if (status !== 'ready' || !map) return;
    const source = map.getSource<GeoJSONSource>(SOURCE);
    if (!source) return;
    const current = pointsRef.current;
    // Popup đang mở có thể chỉ tới điểm, hay vòng nhóm (id vòng được dùng lại), không còn nữa.
    popupRef.current?.remove();
    source.setData(toFeatureCollection(current));
    if (fittedRef.current !== fitOnRef.current) {
      fittedRef.current = fitOnRef.current;
      const bounds = focusBounds(current);
      // Báo lại khung kể cả khi khớp xong khung không đổi: tập điểm đã đổi, danh sách cần biết.
      lastAreaRef.current = null;
      if (bounds) map.fitBounds(bounds, FIT_OPTIONS);
    }
  }, [status, pointsKey]);

  useEffect(() => {
    const map = mapRef.current;
    if (status !== 'ready' || !map) return;
    const source = map.getSource<GeoJSONSource>(HIGHLIGHT_SOURCE);
    const point = highlightId ? pointsRef.current.find((p) => p.id === highlightId) : undefined;
    source?.setData(toFeatureCollection(point ? [point] : []));
  }, [status, highlightId]);

  const focusSeq = focus?.seq;
  useEffect(() => {
    const map = mapRef.current;
    const target = focusRef.current;
    if (status !== 'ready' || !map || !target) return;
    // Popup bám toạ độ (đã xếp lệch) nên mở ngay và đi theo trong lúc bay.
    const point = openPointRef.current?.(target.id, true);
    if (!point) return;
    map.flyTo({ center: [point.lon, point.lat], zoom: Math.max(map.getZoom(), FOCUS_MIN_ZOOM) });
  }, [status, focusSeq]);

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

/**
 * Nguồn `places` và các layer, dưới lên trên: bóng ghim, ghim, ghim đang rê, tên, điểm tô sáng.
 * Ghim to dần theo zoom (chấm nhỏ khi nhìn cả thành phố). Màu đọc từ biến CSS của khung.
 */
function addPlacesLayers(map: MapLibreMap, container: HTMLElement) {
  const css = getComputedStyle(container);
  const pin = css.getPropertyValue('--pin').trim();
  const pinHover = css.getPropertyValue('--pin-hover').trim();
  const pinActive = css.getPropertyValue('--pin-active').trim();
  const ring = css.getPropertyValue('--pin-ring').trim();
  const shadow = css.getPropertyValue('--pin-shadow').trim();
  const label = css.getPropertyValue('--pin-label').trim();
  // [zoom, giá trị] nối thẳng: zoom 11 (cả thành phố) → 14 (quận) → 17 (đường phố).
  const byZoom = (at11: number, at14: number, at17: number): ExpressionSpecification => [
    'interpolate',
    ['linear'],
    ['zoom'],
    11,
    at11,
    14,
    at14,
    17,
    at17,
  ];

  map.addSource(SOURCE, { type: 'geojson', data: toFeatureCollection([]) });
  map.addLayer({
    id: 'point-shadow',
    type: 'circle',
    source: SOURCE,
    paint: {
      'circle-color': shadow,
      'circle-radius': byZoom(5.5, 9, 11),
      'circle-blur': 0.7,
      'circle-translate': [0, 1.5],
    },
  });
  map.addLayer({
    id: POINT_LAYER,
    type: 'circle',
    source: SOURCE,
    paint: {
      'circle-color': pin,
      'circle-radius': byZoom(4, 6, 7.5),
      'circle-stroke-width': byZoom(1.5, 2, 2.5),
      'circle-stroke-color': ring,
    },
  });
  map.addLayer({
    id: POINT_HOVER_LAYER,
    type: 'circle',
    source: SOURCE,
    filter: NO_HOVER,
    paint: {
      'circle-color': pinHover,
      'circle-radius': byZoom(6, 8, 9.5),
      'circle-stroke-width': byZoom(2, 2.5, 3),
      'circle-stroke-color': ring,
    },
  });
  map.addLayer({
    id: LABEL_LAYER,
    type: 'symbol',
    source: SOURCE,
    minzoom: LABEL_MIN_ZOOM,
    layout: {
      'text-field': ['get', 'name'],
      'text-font': labelFont(map),
      'text-size': 12,
      'text-anchor': 'left',
      'text-offset': [0.9, 0],
      'text-max-width': 9,
      'text-optional': true,
    },
    paint: {
      'text-color': label,
      'text-halo-color': ring,
      'text-halo-width': 1.5,
    },
  });
  map.addSource(HIGHLIGHT_SOURCE, { type: 'geojson', data: toFeatureCollection([]) });
  map.addLayer({
    id: 'highlight-halo',
    type: 'circle',
    source: HIGHLIGHT_SOURCE,
    paint: { 'circle-color': pinActive, 'circle-opacity': 0.25, 'circle-radius': 20 },
  });
  map.addLayer({
    id: 'highlight',
    type: 'circle',
    source: HIGHLIGHT_SOURCE,
    paint: {
      'circle-color': pinActive,
      'circle-radius': 9,
      'circle-stroke-width': 3,
      'circle-stroke-color': ring,
    },
  });
}

/**
 * Font cho tên điểm: phải là font style đang dùng có sẵn. Ưu tiên font thường (không nghiêng),
 * rồi font của layer chữ đầu tiên, cuối cùng là `LABEL_FONT_FALLBACK`.
 */
function labelFont(map: MapLibreMap): string[] {
  const fonts: string[][] = [];
  for (const layer of map.getStyle().layers) {
    if (layer.type !== 'symbol') continue;
    const font: unknown = layer.layout?.['text-font'];
    if (
      Array.isArray(font) &&
      font.length > 0 &&
      font.every((name): name is string => typeof name === 'string')
    ) {
      fonts.push(font);
    }
  }
  return (
    fonts.find((font) => font.some((name) => /regular/i.test(name))) ??
    fonts[0] ??
    LABEL_FONT_FALLBACK
  );
}

function toFeatureCollection(points: MapPoint[]): SourceData {
  return {
    type: 'FeatureCollection',
    features: points.map((p) => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [p.lon, p.lat] },
      properties: { id: p.id, name: p.name },
    })),
  };
}

function detailLink(
  href: string,
  text: string,
  className: string | undefined,
  navigate: (href: string) => void,
): HTMLAnchorElement {
  const link = document.createElement('a');
  link.className = className ?? '';
  link.href = href;
  link.textContent = text;
  link.addEventListener('click', (event) => {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
      return;
    }
    event.preventDefault();
    navigate(href);
  });
  return link;
}

function popupContent(point: MapPoint, navigate: (href: string) => void): HTMLElement {
  const body = document.createElement('div');
  body.className = styles.popupBody ?? '';
  body.setAttribute('role', 'dialog');
  body.setAttribute('aria-label', point.name);

  const title = document.createElement('strong');
  title.className = styles.popupTitle ?? '';
  title.textContent = point.name;
  body.append(title);

  for (const line of point.details ?? []) {
    const row = document.createElement('span');
    row.className = styles.popupMeta ?? '';
    row.textContent = line;
    body.append(row);
  }

  if (point.href) body.append(detailLink(point.href, 'Xem chi tiết', styles.popupLink, navigate));
  return body;
}
