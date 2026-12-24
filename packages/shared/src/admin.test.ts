import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  APPLICATION_STATUSES,
  AdminApplications,
  AdminOverview,
  AdminPlaceReport,
  AdminPost,
  AdminPosts,
  AdminReport,
  AdminReports,
  Application,
  BusinessApplicationInput,
  BusinessFlag,
  Businesses,
  CompanionVisibility,
  MyBusinessApplication,
  PLACE_REPORT_REASONS,
  PlaceReportInput,
  PlaceReportReviewInput,
  REPORT_STATUSES,
  ReportReviewInput,
  AdminReviewInput,
} from './admin';
import { POST_STATUSES, Post, Profile } from './posts';

const admin = readFileSync(new URL('../../../docs/contract/admin.md', import.meta.url), 'utf8');
const posts = readFileSync(new URL('../../../docs/contract/posts.md', import.meta.url), 'utf8');

/** Khối ```json đầu tiên sau tiêu đề `heading` trong contract. */
function exampleAfter(contract: string, heading: string): unknown {
  const from = contract.indexOf(heading);
  expect(from, `contract có mục "${heading}"`).toBeGreaterThanOrEqual(0);
  const block = /```json\n([\s\S]*?)\n```/.exec(contract.slice(from))?.[1];
  expect(block, `mục "${heading}" có ví dụ JSON`).toBeDefined();
  return JSON.parse(block ?? 'null');
}

const USER = '6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22';
const OTHER = '0b7e1d2c-1111-4222-8333-944455556666';
const author = { id: USER, displayName: 'Linh', avatarPath: null, isVerifiedBusiness: true };

const post = {
  id: '11111111-2222-4333-8444-555555555555',
  kind: 'promo',
  status: 'pending',
  reviewNote: null,
  body: 'Giảm 20% cà phê sáng',
  imagePaths: ['a/1.jpg'],
  imagePath: 'a/1.jpg',
  createdAt: '2026-12-22T09:00:00.123456Z',
  author,
  place: null,
  likeCount: 0,
  likedByMe: false,
  comments: [],
};

const application = {
  id: '5c2e0000-1111-4222-8333-944455556666',
  status: 'pending',
  businessName: 'Cà phê Phố Cũ',
  contact: '0901 234 567',
  detail: null,
  placeId: 'p012',
  reviewNote: null,
  reviewedAt: null,
  createdAt: '2026-12-22T09:00:00.123456Z',
};

const report = {
  id: '8d4a0000-1111-4222-8333-944455556666',
  status: 'open',
  reason: 'spam',
  detail: 'Gửi link quảng cáo',
  reporter: author,
  reported: { ...author, id: OTHER, isVerifiedBusiness: false },
  reportedHidden: false,
  otherReportCount: 2,
  createdAt: '2026-12-20T10:00:00.000000Z',
  updatedAt: '2026-12-21T08:00:00.000000Z',
  resolutionNote: null,
  resolvedAt: null,
};

describe('ví dụ và trạng thái trong contract (docs/contract/admin.md)', () => {
  it('Application của mục 4.0 parse được', () => {
    const a = Application.parse(exampleAfter(admin, '### 4.0 Tài nguyên'));
    expect(a.businessName).toBe('Cà phê Phố Cũ');
    expect(MyBusinessApplication.parse({ application: null }).application).toBeNull();
  });

  it('AdminReport của mục 5.0 có đủ trường của ví dụ', () => {
    const from = admin.indexOf('**AdminReport**');
    const block = /```json\n([\s\S]*?)\n```/.exec(admin.slice(from))?.[1] ?? '';
    for (const key of Object.keys(report)) expect(block, key).toContain(`"${key}"`);
  });

  it('mọi trạng thái web biết đều có trong contract', () => {
    for (const s of [...APPLICATION_STATUSES, ...REPORT_STATUSES]) {
      expect(admin, s).toContain(`\`${s}\``);
    }
    for (const s of POST_STATUSES) expect(posts, s).toContain(`"${s}"`);
  });
});

describe('response của admin', () => {
  it('overview: số nguyên không âm', () => {
    const body = { pendingPosts: 3, pendingApplications: 0, openReports: 1, openPlaceReports: 2 };
    expect(AdminOverview.parse(body)).toEqual(body);
    // Api bản trước chưa có openPlaceReports.
    expect(AdminOverview.parse({ ...body, openPlaceReports: undefined }).openPlaceReports).toBe(0);
    expect(AdminOverview.safeParse({ ...body, openReports: -1 }).success).toBe(false);
    expect(AdminOverview.safeParse({ ...body, pendingPosts: 1.5 }).success).toBe(false);
  });

  it('AdminPost = Post + reviewedAt + reviewedBy; danh sách có nextBefore', () => {
    const p = AdminPost.parse({ ...post, reviewedAt: null, reviewedBy: null });
    expect(p.status).toBe('pending');
    expect(p.imagePaths).toEqual(['a/1.jpg']);
    const page = AdminPosts.parse({
      posts: [
        {
          ...post,
          status: 'rejected',
          reviewNote: 'Sai giá',
          reviewedAt: post.createdAt,
          reviewedBy: OTHER,
        },
      ],
      nextBefore: null,
    });
    expect(page.posts[0]?.reviewNote).toBe('Sai giá');
    expect(AdminPost.safeParse(post).success).toBe(false);
    // Mục 6: trạng thái lạ không làm hỏng cả danh sách.
    expect(
      AdminPost.parse({ ...post, status: 'archived', reviewedAt: null, reviewedBy: null }).status,
    ).toBe('archived');
  });

  it('đơn của admin kèm người nộp; trạng thái lạ vẫn đọc được (mục 6)', () => {
    const r = AdminApplications.parse({
      applications: [{ ...application, status: 'withdrawn', applicant: author }],
    });
    expect(r.applications[0]?.applicant.displayName).toBe('Linh');
    expect(AdminApplications.safeParse({ applications: [application] }).success).toBe(false);
  });

  it('doanh nghiệp, cờ doanh nghiệp, báo cáo', () => {
    expect(
      Businesses.parse({
        businesses: [{ id: USER, displayName: 'Phố Cũ', avatarPath: null, approvedAt: null }],
      }).businesses,
    ).toHaveLength(1);
    expect(BusinessFlag.parse({ userId: USER, isVerifiedBusiness: false }).isVerifiedBusiness).toBe(
      false,
    );
    expect(AdminReports.parse({ reports: [report] }).reports[0]?.otherReportCount).toBe(2);
    expect(AdminReport.safeParse({ ...report, otherReportCount: -1 }).success).toBe(false);
    expect(AdminReport.safeParse({ ...report, reportedHidden: undefined }).success).toBe(false);
  });

  it('ẩn, bỏ ẩn khỏi gợi ý (mục 5.10): hidden là boolean', () => {
    expect(admin).toContain('`{ "userId": "…", "hidden": bool }`');
    expect(CompanionVisibility.parse({ userId: USER, hidden: false })).toEqual({
      userId: USER,
      hidden: false,
    });
    expect(CompanionVisibility.safeParse({ userId: USER, hidden: 'false' }).success).toBe(false);
    expect(CompanionVisibility.safeParse({ userId: USER }).success).toBe(false);
  });
});

describe('Post và Profile sau F9 (docs/contract/posts.md)', () => {
  it('đọc status và reviewNote', () => {
    const p = Post.parse({ ...post, status: 'rejected', reviewNote: 'Ảnh không rõ' });
    expect(p.status).toBe('rejected');
    expect(p.reviewNote).toBe('Ảnh không rõ');
    expect(Post.safeParse({ ...post, status: 'hidden' }).success).toBe(false);
  });

  it('api bản trước (chưa có status, reviewNote, isAdmin) vẫn đọc được', () => {
    const old: Partial<typeof post> = { ...post };
    delete old.status;
    delete old.reviewNote;
    const p = Post.parse(old);
    expect(p.status).toBe('approved');
    expect(p.reviewNote).toBeNull();
    expect(Profile.parse({ ...author, bio: null }).isAdmin).toBe(false);
    expect(Profile.parse({ ...author, bio: null, isAdmin: true }).isAdmin).toBe(true);
  });
});

describe('observer chỉ đọc (docs/contract/posts.md mục 3, admin.md 5.13–5.18)', () => {
  it('Profile của contract có isObserver', () => {
    const section = posts.slice(posts.indexOf('### Profile'), posts.indexOf('## 4. Endpoint'));
    expect(section).toContain('"isObserver": false');
  });

  it('đọc isObserver tách khỏi isAdmin, thiếu là false', () => {
    const me = Profile.parse({ ...author, bio: null, isAdmin: false, isObserver: true });
    expect(me.isObserver).toBe(true);
    expect(me.isAdmin).toBe(false);
    expect(Profile.parse({ ...author, bio: null, isAdmin: true }).isObserver).toBe(false);
    expect(Profile.safeParse({ ...author, bio: null, isObserver: 'true' }).success).toBe(false);
  });
});

describe('báo sai thông tin địa điểm (mục 4.3, 5.11, 5.12)', () => {
  it('lỗi web gửi khớp bảng của contract', () => {
    const section = admin.slice(admin.indexOf('### 4.3'), admin.indexOf('## 5. Admin'));
    const codes = [...section.matchAll(/^\| `([a-z_]+)`/gm)].map((m) => m[1]);
    expect(codes.filter((c) => c !== 'reason' && c !== 'detail')).toEqual([
      ...PLACE_REPORT_REASONS,
    ]);
  });

  it('AdminPlaceReport có đủ trường của ví dụ', () => {
    const from = admin.indexOf('**AdminPlaceReport**');
    const block = /```json\n([\s\S]*?)\n```/.exec(admin.slice(from))?.[1] ?? '';
    const example = JSON.parse(block.replace('Author', JSON.stringify(author))) as unknown;
    expect(AdminPlaceReport.parse(example).place.id).toBe('p012');
    for (const key of Object.keys(AdminPlaceReport.shape)) expect(block).toContain(`"${key}"`);
  });

  it('"Lỗi khác" bắt buộc có ghi chú', () => {
    const base = { placeId: 'p012', reason: 'closed', detail: '' };
    expect(PlaceReportInput.parse(base).detail).toBeNull();
    expect(PlaceReportInput.safeParse({ ...base, reason: 'other' }).success).toBe(false);
    expect(PlaceReportInput.safeParse({ ...base, reason: 'spam' }).success).toBe(false);
    expect(PlaceReportInput.safeParse({ ...base, placeId: 'p12' }).success).toBe(false);
    expect(PlaceReportReviewInput.parse({ decision: 'dismiss', note: ' ' }).note).toBeNull();
  });
});

describe('form của admin', () => {
  it('từ chối bắt buộc có lý do; duyệt không cần', () => {
    expect(AdminReviewInput.parse({ decision: 'approve', note: '  ' })).toEqual({
      decision: 'approve',
      note: null,
    });
    const r = AdminReviewInput.safeParse({ decision: 'reject', note: '   ' });
    expect(r.error?.flatten().fieldErrors.note?.[0]).toBe('Nhập lý do từ chối.');
    expect(AdminReviewInput.parse({ decision: 'reject', note: 'Sai\r\ngiá' }).note).toBe(
      'Sai\ngiá',
    );
    expect(AdminReviewInput.safeParse({ decision: 'delete', note: null }).success).toBe(false);
  });

  it('ghi chú quá 500 ký tự hoặc có ký tự điều khiển bị từ chối', () => {
    expect(AdminReviewInput.safeParse({ decision: 'reject', note: 'a'.repeat(501) }).success).toBe(
      false,
    );
    expect(AdminReviewInput.safeParse({ decision: 'reject', note: 'a'.repeat(500) }).success).toBe(
      true,
    );
    expect(AdminReviewInput.safeParse({ decision: 'reject', note: 'a\u0000b' }).success).toBe(
      false,
    );
  });

  it('ẩn hồ sơ chỉ đi với resolve', () => {
    expect(ReportReviewInput.parse({ decision: 'resolve', hideProfile: true, note: null })).toEqual(
      { decision: 'resolve', hideProfile: true, note: null },
    );
    expect(ReportReviewInput.parse({ decision: 'dismiss', note: null }).hideProfile).toBe(false);
    const r = ReportReviewInput.safeParse({ decision: 'dismiss', hideProfile: true, note: null });
    expect(r.error?.flatten().fieldErrors.hideProfile?.[0]).toMatch(/đã xử lý/);
  });

  it('đơn doanh nghiệp: cắt khoảng trắng, giới hạn độ dài, địa điểm dạng p001', () => {
    expect(
      BusinessApplicationInput.parse({
        businessName: '  Phố Cũ ',
        contact: ' 0901 ',
        detail: '',
        placeId: null,
      }),
    ).toEqual({ businessName: 'Phố Cũ', contact: '0901', detail: null, placeId: null });
    const base = { businessName: 'x', contact: 'y', detail: null };
    expect(BusinessApplicationInput.safeParse({ ...base, businessName: ' ' }).success).toBe(false);
    expect(
      BusinessApplicationInput.safeParse({ ...base, businessName: 'a'.repeat(81) }).success,
    ).toBe(false);
    expect(BusinessApplicationInput.safeParse({ ...base, contact: 'a'.repeat(121) }).success).toBe(
      false,
    );
    expect(BusinessApplicationInput.safeParse({ ...base, placeId: "p001' or 1=1" }).success).toBe(
      false,
    );
    expect(BusinessApplicationInput.parse({ ...base, placeId: 'p012' }).placeId).toBe('p012');
  });
});
