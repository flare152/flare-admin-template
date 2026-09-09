import { http, unwrap, type ApiResponse } from './http';
export interface AssetInput {
  code: string;
  name: string;
  location: string;
  custodian: string;
  description: string;
  quantity: number;
  is_active: boolean;
}
export interface AssetRecord extends AssetInput {
  id: string;
  revision: number;
  created_at: number;
  updated_at: number;
}
export interface AssetPage {
  items: AssetRecord[];
  total: number;
  page: number;
  page_size: number;
}
const path = '/api/v1/admin/system/assets';
export const listAsset = (page: number, keyword: string) =>
  unwrap(http.get<ApiResponse<AssetPage>>(path, { params: { page, keyword } }));
export const saveAsset = (input: AssetInput, row?: AssetRecord) =>
  row
    ? unwrap(
        http.put<ApiResponse<AssetRecord>>(path + '/' + row.id, { input, revision: row.revision }),
      )
    : unwrap(http.post<ApiResponse<AssetRecord>>(path, input));
export const deleteAsset = (row: AssetRecord) =>
  unwrap(
    http.delete<ApiResponse<string>>(path + '/' + row.id, { params: { revision: row.revision } }),
  );
