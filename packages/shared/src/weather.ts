import { z } from 'zod';

/** Số ngày của mỗi response (docs/contract/weather.md mục 3); cùng `DAYS` trong apps/api/src/weather/mod.rs. */
export const WEATHER_DAYS = 14;

/** Mục 2 của contract: mọi `type` lỗi, status và title của nó. */
export const WEATHER_PROBLEMS = {
  'method-not-allowed': { status: 405, title: 'Method not allowed' },
  internal: { status: 500, title: 'Internal error' },
  'weather-unavailable': { status: 503, title: 'Weather unavailable' },
} as const satisfies Record<string, { status: number; title: string }>;
export type WeatherProblemSlug = keyof typeof WEATHER_PROBLEMS;

/** Ngày lễ của một ngày; khớp `HolidayView` trong apps/api/src/weather/mod.rs. */
export const Holiday = z
  .object({
    name: z.string(),
    nameEn: z.string(),
  })
  .passthrough();
export type Holiday = z.infer<typeof Holiday>;

/** Một ngày dự báo (docs/contract/weather.md mục 3); khớp `DayView`. Số đo là số thực, không phải tiền. */
export const WeatherDay = z
  .object({
    day: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
    // Mã WMO có thể có mã mới: không phải enum.
    weatherCode: z.number().int(),
    summary: z.string(),
    rainProbabilityMax: z.number().int().min(0).max(100),
    precipitationMm: z.number().min(0),
    tempMaxC: z.number().nullable(),
    tempMinC: z.number().nullable(),
    rainy: z.boolean(),
    holiday: Holiday.nullable(),
  })
  .passthrough();
export type WeatherDay = z.infer<typeof WeatherDay>;

/** `GET /weather` (docs/contract/weather.md mục 3); khớp `WeatherView`. */
export const Weather = z
  .object({
    location: z
      .object({
        name: z.string(),
        lat: z.number(),
        lon: z.number(),
        timezone: z.string(),
      })
      .passthrough(),
    holidaysAvailable: z.boolean(),
    days: z.array(WeatherDay).length(WEATHER_DAYS),
  })
  .passthrough();
export type Weather = z.infer<typeof Weather>;
