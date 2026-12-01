'use client';

import 'maplibre-gl/dist/maplibre-gl.css';
import type {
  ErrorEvent,
  GeoJSONSource,
  Map as MapLibreMap,
  MapGeoJSONFeature,
  Popup,
} from 'maplibre-gl';
import { useRouter } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import {
  CLUSTER_FONT_FALLBACK,
  CLUSTER_MAX_ZOOM,
  MAP_CENTER,
  MAP_FIT_MAX_ZOOM,
  MAP_STYLE_URL,
  MAP_ZOOM,
} from '@/lib/map/config';
import { focusBounds, type Bounds } from '@/lib/places/map';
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
const CLUSTER_LAYER = 'clusters';
const POINT_LAYER = 'point';
/** Nguồn riêng, không gom nhóm, chỉ chứa điểm đang được tô sáng: thấy được cả khi điểm đó đang nằm trong một vòng nhóm. */
const HIGHLIGHT_SOURCE = 'places-highlight';
/** Số điểm tối đa liệt kê khi bấm một vòng nhóm không tách được nữa. */
const CLUSTER_LIST_LIMIT = 20;

/**
 * Bản đồ MapLibre dùng chung (Khám phá, Chi tiết địa điểm; sau này F3, F5). Trang quyết định
 * kích thước khung qua `className`. Thư viện chỉ được nạp khi khung có kích thước, nên bản đồ
 * đang bị ẩn (màn hẹp, chế độ Danh sách) không tải gì.
 *
 * Ghim vẽ trên canvas từ một nguồn GeoJSON; zoom xa thì ghim gần nhau gom thành vòng ghi số.
 * `fitKey`: khung nhìn chỉ khớp lại vào các điểm khi giá trị này đổi (mặc định: khi tập điểm
 * đổi). `onAreaChange`: khung đang xem sau mỗi lần kéo, zoom; `null` khi bản đồ bị ẩn.
 * `highlightId`: điểm được tô sáng, vẽ đè lên trên cả vòng nhóm.
 * `compact`: bản đồ nhỏ nằm giữa trang, không gom nhóm. Ghi nguồn thu thành nút "i" (trang tự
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
}: {
  points: MapPoint[];
  ariaLabel: string;
  className?: string;
  fitKey?: string;
  compact?: boolean;
  onAreaChange?: (area: Bounds | null) => void;
  highlightId?: string | null;
}) {
  const router = useRouter();
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MapLibreMap | null>(null);
  const pointsRef = useRef(points);
  const routerRef = useRef(router);
  const onAreaChangeRef = useRef(onAreaChange);
  const fittedRef = useRef<string | null>(null);
  const popupRef = useRef<Popup | null>(null);
  const [status, setStatus] = useState<Status>('idle');

  const pointsKey = points.map((p) => `${p.id}:${p.lat},${p.lon}`).join('|');
  const fitOn = fitKey ?? pointsKey;
  const fitOnRef = useRef(fitOn);

  useEffect(() => {
    pointsRef.current = points;
    fitOnRef.current = fitOn;
    routerRef.current = router;
    onAreaChangeRef.current = onAreaChange;
  });

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    let cancelled = false;
    let started = false;
    let hidden = false;
    // Khung báo lần trước: `resize()` cũng phát `moveend`; khung không đổi thì không báo lại,
    // để danh sách không bị đưa về trang đầu ("Xem thêm") vô cớ.
    let lastArea: string | null = null;

    const reportArea = (map: MapLibreMap) => {
      if (cancelled || hidden) return;
      const b = map.getBounds();
      const area: Bounds = [
        [b.getWest(), b.getSouth()],
        [b.getEast(), b.getNorth()],
      ];
      const key = area.flat().join(',');
      if (key === lastArea) return;
      lastArea = key;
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
          addPlacesLayers(map, container, !compact);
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
          layers: [CLUSTER_LAYER, POINT_LAYER],
        });
        if (hit.length === 0) popup.remove();
      });

      const showPopup = (key: string, at: LngLat, content: HTMLElement) => {
        if (popup.isOpen()) {
          const same = openKey === key;
          popup.remove();
          if (same) return;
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

      const expandCluster = async (
        source: GeoJSONSource,
        clusterId: number,
        count: number,
        at: LngLat,
      ) => {
        try {
          const zoom = await source.getClusterExpansionZoom(clusterId);
          if (mapRef.current !== map) return;
          if (zoom <= CLUSTER_MAX_ZOOM && map.getZoom() < CLUSTER_MAX_ZOOM) {
            map.easeTo({ center: at, zoom });
            return;
          }
          // Các điểm trùng toạ độ không bao giờ tách ra: liệt kê chúng thay vì zoom tiếp.
          const leaves = await source.getClusterLeaves(clusterId, CLUSTER_LIST_LIMIT, 0);
          if (mapRef.current !== map) return;
          const listed = leaves
            .map((leaf) => findPoint(leaf.properties?.['id']))
            .filter((p): p is MapPoint => p !== undefined);
          if (listed.length > 0) {
            showPopup(`cluster:${clusterId}`, at, clusterContent(listed, count, navigate));
          }
        } catch {
          // Nguồn được thay dữ liệu trong lúc chờ: vòng nhóm này không còn, bỏ qua cú bấm.
        }
      };

      map.on('click', CLUSTER_LAYER, (event) => {
        const feature = event.features?.[0];
        const source = map.getSource<GeoJSONSource>(SOURCE);
        const clusterId: unknown = feature?.properties['cluster_id'];
        const count: unknown = feature?.properties['point_count'];
        const at = feature && pointOf(feature);
        if (!source || typeof clusterId !== 'number' || typeof count !== 'number' || !at) return;
        void expandCluster(source, clusterId, count, at);
      });

      map.on('click', POINT_LAYER, (event) => {
        const point = findPoint(event.features?.[0]?.properties['id']);
        if (!point?.href) return;
        showPopup(`point:${point.id}`, [point.lon, point.lat], popupContent(point, navigate));
      });

      map.on('mouseenter', CLUSTER_LAYER, () => {
        map.getCanvas().style.cursor = 'pointer';
      });
      map.on('mouseenter', POINT_LAYER, (event) => {
        if (findPoint(event.features?.[0]?.properties['id'])?.href) {
          map.getCanvas().style.cursor = 'pointer';
        }
      });
      for (const layer of [CLUSTER_LAYER, POINT_LAYER]) {
        map.on('mouseleave', layer, () => {
          map.getCanvas().style.cursor = '';
        });
      }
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

/** Nguồn `places` và ba layer: vòng nhóm, số trên vòng, ghim. Màu đọc từ biến CSS của khung. */
function addPlacesLayers(map: MapLibreMap, container: HTMLElement, cluster: boolean) {
  const css = getComputedStyle(container);
  const pin = css.getPropertyValue('--pin').trim();
  const pinActive = css.getPropertyValue('--pin-active').trim();
  const ring = css.getPropertyValue('--pin-ring').trim();

  map.addSource(SOURCE, {
    type: 'geojson',
    data: toFeatureCollection([]),
    cluster,
    clusterRadius: 44,
    clusterMaxZoom: CLUSTER_MAX_ZOOM,
  });
  map.addLayer({
    id: CLUSTER_LAYER,
    type: 'circle',
    source: SOURCE,
    filter: ['has', 'point_count'],
    paint: {
      'circle-color': pin,
      'circle-radius': ['step', ['get', 'point_count'], 16, 10, 19, 50, 23],
      'circle-stroke-width': 3,
      'circle-stroke-color': ring,
    },
  });
  map.addLayer({
    id: 'cluster-count',
    type: 'symbol',
    source: SOURCE,
    filter: ['has', 'point_count'],
    layout: {
      'text-field': ['get', 'point_count_abbreviated'],
      'text-font': clusterFont(map),
      'text-size': 13,
      'text-allow-overlap': true,
    },
    paint: { 'text-color': ring },
  });
  map.addLayer({
    id: POINT_LAYER,
    type: 'circle',
    source: SOURCE,
    filter: ['!', ['has', 'point_count']],
    paint: {
      'circle-color': pin,
      'circle-radius': 8,
      'circle-stroke-width': 3,
      'circle-stroke-color': ring,
    },
  });
  map.addSource(HIGHLIGHT_SOURCE, { type: 'geojson', data: toFeatureCollection([]) });
  map.addLayer({
    id: 'highlight',
    type: 'circle',
    source: HIGHLIGHT_SOURCE,
    paint: {
      'circle-color': pinActive,
      'circle-radius': 12,
      'circle-stroke-width': 4,
      'circle-stroke-color': ring,
    },
  });
}

/**
 * Font cho số trên vòng nhóm: phải là font style đang dùng có sẵn. Ưu tiên font đậm, rồi font
 * của layer chữ đầu tiên, cuối cùng là `CLUSTER_FONT_FALLBACK`.
 */
function clusterFont(map: MapLibreMap): string[] {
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
    fonts.find((font) => font.some((name) => /bold/i.test(name))) ??
    fonts[0] ??
    CLUSTER_FONT_FALLBACK
  );
}

function toFeatureCollection(points: MapPoint[]): SourceData {
  return {
    type: 'FeatureCollection',
    features: points.map((p) => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [p.lon, p.lat] },
      properties: { id: p.id },
    })),
  };
}

function pointOf(feature: MapGeoJSONFeature): LngLat | null {
  if (feature.geometry.type !== 'Point') return null;
  const [lon, lat] = feature.geometry.coordinates;
  return lon === undefined || lat === undefined ? null : [lon, lat];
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

/** Popup cho một vòng nhóm không tách thêm được: mỗi điểm một link sang trang chi tiết. */
function clusterContent(
  points: MapPoint[],
  count: number,
  navigate: (href: string) => void,
): HTMLElement {
  const body = document.createElement('div');
  body.className = styles.popupBody ?? '';
  body.setAttribute('role', 'dialog');
  body.setAttribute('aria-label', `${count} điểm ở sát nhau`);

  const title = document.createElement('strong');
  title.className = styles.popupTitle ?? '';
  title.textContent = `${count} điểm ở sát nhau`;
  body.append(title);

  const list = document.createElement('ul');
  list.className = styles.popupList ?? '';
  for (const point of points) {
    const item = document.createElement('li');
    item.append(
      point.href
        ? detailLink(point.href, point.name, styles.popupListLink, navigate)
        : document.createTextNode(point.name),
    );
    list.append(item);
  }
  body.append(list);
  if (count > points.length) {
    const more = document.createElement('span');
    more.className = styles.popupMeta ?? '';
    more.textContent = `…và ${count - points.length} điểm khác`;
    body.append(more);
  }
  return body;
}
