'use server';

import { CapInput, JoinTripInput, NewTripInput } from '@atp/shared';
import { revalidatePath } from 'next/cache';
import { redirect } from 'next/navigation';
import { ApiProblem } from '@/lib/api-server';
import { TRIPS_PATH, tripPath } from '@/lib/auth/routes';
import { currentUser } from '@/lib/supabase/server';
import * as api from '@/lib/trips/api';
import { tripErrorMessage } from '@/lib/trips/errors';

// Nhóm đi chơi được lưu qua api Rust (docs/contract/trips.md). Supabase ở đây chỉ để biết ai
// đang đăng nhập; mọi quyền (chỉ người tạo đổi tổng, chỉ cap của mình) do api và RLS quyết.

export type TripFormState = {
  /** Lỗi chung, hiện phía trên form. */
  error?: string;
  fieldErrors?: { name?: string; budgetVnd?: string; capVnd?: string };
  /** Câu báo thành công, vd. "Đã lưu". */
  notice?: string;
  /** Giá trị đang gõ, để form giữ lại khi lưu không thành. */
  values?: Record<string, string>;
};

function text(form: FormData, name: string): string {
  const v = form.get(name);
  return typeof v === 'string' ? v : '';
}

async function failed(step: string, e: unknown, values?: Record<string, string>) {
  const what = e instanceof Error ? e.message : String(e);
  console.warn(`[trips] ${step} failed: ${what}`);
  return { error: tripErrorMessage(e), values };
}

/** 4.1: tạo trip rồi chuyển tới trang của nó. */
export async function createTripAction(
  _prev: TripFormState,
  form: FormData,
): Promise<TripFormState> {
  const values = { name: text(form, 'name'), budgetVnd: text(form, 'budgetVnd') };
  if (!(await currentUser())) return { error: 'Đăng nhập để tạo nhóm.', values };
  const parsed = NewTripInput.safeParse(values);
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { fieldErrors: { name: fe.name?.[0], budgetVnd: fe.budgetVnd?.[0] }, values };
  }
  let id: string;
  try {
    id = (await api.createTrip(parsed.data)).id;
  } catch (e) {
    return failed('create', e, values);
  }
  revalidatePath(TRIPS_PATH);
  redirect(tripPath(id));
}

/** 4.4: tên và tổng ngân sách (người tạo). */
export async function updateTripAction(
  tripId: string,
  _prev: TripFormState,
  form: FormData,
): Promise<TripFormState> {
  const values = { name: text(form, 'name'), budgetVnd: text(form, 'budgetVnd') };
  const parsed = NewTripInput.safeParse(values);
  if (!parsed.success) {
    const fe = parsed.error.flatten().fieldErrors;
    return { fieldErrors: { name: fe.name?.[0], budgetVnd: fe.budgetVnd?.[0] }, values };
  }
  try {
    const trip = await api.updateTrip(tripId, parsed.data);
    revalidatePath(tripPath(tripId));
    return {
      notice: 'Đã lưu.',
      values: { name: trip.name, budgetVnd: String(trip.budgetVnd) },
    };
  } catch (e) {
    return failed('update', e, values);
  }
}

/** 4.5: cap của chính người đang đăng nhập; để trống là bỏ cap. */
export async function setMyCapAction(
  tripId: string,
  _prev: TripFormState,
  form: FormData,
): Promise<TripFormState> {
  const values = { capVnd: text(form, 'capVnd') };
  const user = await currentUser();
  if (!user) return { error: 'Đăng nhập để đặt mức chi.', values };
  const parsed = CapInput.safeParse(values);
  if (!parsed.success) {
    return { fieldErrors: { capVnd: parsed.error.issues[0]?.message }, values };
  }
  try {
    const trip = await api.setMyCap(tripId, user.id, parsed.data.capVnd);
    revalidatePath(tripPath(tripId));
    const mine = trip.members.find((m) => m.isMe)?.capVnd ?? null;
    return {
      notice: mine === null ? 'Đã bỏ mức chi tối đa.' : 'Đã lưu mức chi tối đa.',
      values: { capVnd: mine === null ? '' : String(mine) },
    };
  } catch (e) {
    return failed('set cap', e, values);
  }
}

/** 4.6: link mời mới (người tạo); link cũ hết dùng. */
export async function newInviteAction(
  tripId: string,
  _prev: TripFormState,
  _form: FormData,
): Promise<TripFormState> {
  try {
    await api.newInvite(tripId);
    revalidatePath(tripPath(tripId));
    return { notice: 'Đã tạo link mới. Link cũ không dùng được nữa.' };
  } catch (e) {
    return failed('new invite', e);
  }
}

/** 4.8: tự rời nhóm, rồi về danh sách nhóm. */
export async function leaveTripAction(
  tripId: string,
  _prev: TripFormState,
  _form: FormData,
): Promise<TripFormState> {
  const user = await currentUser();
  if (!user) return { error: 'Đăng nhập để rời nhóm.' };
  try {
    await api.leaveTrip(tripId, user.id);
  } catch (e) {
    return failed('leave', e);
  }
  revalidatePath(TRIPS_PATH);
  redirect(TRIPS_PATH);
}

/** 4.8: người tạo mời một thành viên ra. */
export async function removeMemberAction(
  tripId: string,
  userId: string,
  _prev: TripFormState,
  _form: FormData,
): Promise<TripFormState> {
  try {
    await api.removeMember(tripId, userId);
  } catch (e) {
    return failed('remove member', e);
  }
  revalidatePath(tripPath(tripId));
  return { notice: 'Đã mời ra khỏi nhóm.' };
}

/** 4.9: người tạo chuyển quyền cho một thành viên. */
export async function transferTripAction(
  tripId: string,
  userId: string,
  _prev: TripFormState,
  _form: FormData,
): Promise<TripFormState> {
  try {
    await api.transferTrip(tripId, userId);
  } catch (e) {
    return failed('transfer', e);
  }
  revalidatePath(tripPath(tripId));
  return { notice: 'Đã chuyển quyền người tạo.' };
}

/** 4.10: người tạo xoá nhóm, rồi về danh sách nhóm. */
export async function deleteTripAction(
  tripId: string,
  _prev: TripFormState,
  _form: FormData,
): Promise<TripFormState> {
  try {
    await api.deleteTrip(tripId);
  } catch (e) {
    return failed('delete', e);
  }
  revalidatePath(TRIPS_PATH);
  redirect(TRIPS_PATH);
}

/** 4.7: vào nhóm bằng token trong link, rồi chuyển tới trang của nhóm. */
export async function joinTripAction(
  token: string,
  _prev: TripFormState,
  _form: FormData,
): Promise<TripFormState> {
  if (!(await currentUser())) return { error: 'Đăng nhập để vào nhóm.' };
  const parsed = JoinTripInput.safeParse({ token });
  if (!parsed.success) return { error: tripErrorMessage(new ApiProblem(404, 'invite-not-found')) };
  let id: string;
  try {
    id = (await api.joinTrip(parsed.data.token)).id;
  } catch (e) {
    return failed('join', e);
  }
  revalidatePath(TRIPS_PATH);
  redirect(tripPath(id));
}
