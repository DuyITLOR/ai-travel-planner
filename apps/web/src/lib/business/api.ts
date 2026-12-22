import { Application, type BusinessApplicationInput, MyBusinessApplication } from '@atp/shared';
import { ApiProblem, apiCall as call } from '@/lib/api-server';

// Đơn xin làm tài khoản doanh nghiệp (docs/contract/admin.md mục 4). Chỉ chạy trên server.

export { ApiProblem };

const ENDPOINT = '/me/business-application';

/** Mục 4.1: đơn mới nhất, `null` khi chưa nộp lần nào. */
export async function fetchMyApplication() {
  return (await call('GET', ENDPOINT, MyBusinessApplication)).application;
}

/** Mục 4.2. */
export function applyBusinessApi(input: BusinessApplicationInput) {
  return call('POST', ENDPOINT, Application, input);
}
