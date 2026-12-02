import { auditReason, http, unwrap, type ApiResponse } from '@/api/http';
import type { IamTenant } from './types';

const base = '/api/v1/admin/tenants';

export async function listTenants(
  params: { keyword?: string; limit?: number; offset?: number } = {},
) {
  return unwrap(http.get<ApiResponse<IamTenant[]>>(base, { params }));
}

export type TenantCreateBody = {
  code: string;
  name: string;
  owner: {
    username: string;
    display_name: string;
    password: string;
    email?: string | null;
    phone?: string | null;
  };
};

/** Creation is deduplicated by `Idempotency-Key`; a retry of the same submission reuses it. */
export async function createTenant(body: TenantCreateBody, idempotencyKey: string) {
  return unwrap(
    http.post<ApiResponse<IamTenant>>(base, body, {
      headers: { 'Idempotency-Key': idempotencyKey },
    }),
  );
}

export async function getTenant(id: string) {
  return unwrap(http.get<ApiResponse<IamTenant>>(`${base}/${encodeURIComponent(id)}`));
}

export type TenantUpdateBody = { revision: number; name?: string; is_active?: boolean };

export async function updateTenant(id: string, body: TenantUpdateBody, reason?: string) {
  return unwrap(
    http.put<ApiResponse<IamTenant>>(`${base}/${encodeURIComponent(id)}`, body, {
      headers: reason ? auditReason(reason) : {},
    }),
  );
}
