import { http, unwrap, type ApiResponse } from './http';

export interface StoredFile {
  id: string;
  name: string;
  size_bytes: number;
  sha256: string;
  created_at: number;
  created_by: string;
}
const base = '/api/v1/admin/system/files';

/** Multipart upload through the shared instance; `onProgress` gets 0–100. */
export const uploadFile = (file: File, onProgress: (percent: number) => void) => {
  const form = new FormData();
  form.append('file', file);
  return unwrap(
    http.post<ApiResponse<StoredFile>>(base, form, {
      headers: { 'Content-Type': undefined },
      onUploadProgress: (e) => onProgress(Math.round((e.loaded / (e.total || file.size)) * 100)),
    }),
  );
};
export const downloadFile = async (id: string) =>
  (await http.get<Blob>(base + '/' + id + '/download', { responseType: 'blob' })).data;
