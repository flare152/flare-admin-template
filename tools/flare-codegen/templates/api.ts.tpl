import {http,unwrap,type ApiResponse} from './http';
export interface @@Entity@@Input {code:string;name:string;@@ts_fields@@}
export interface @@Entity@@Record extends @@Entity@@Input {id:string;revision:number;created_at:number;updated_at:number}
export interface @@Entity@@Page {items:@@Entity@@Record[];total:number;page:number;page_size:number}
const path='/api/v1/admin/system/@@resource@@';
export const list@@Entity@@=(page:number,keyword:string)=>unwrap(http.get<ApiResponse<@@Entity@@Page>>(path,{params:{page,keyword}}));
export const save@@Entity@@=(input:@@Entity@@Input,row?:@@Entity@@Record)=>row
 ? unwrap(http.put<ApiResponse<@@Entity@@Record>>(path+'/'+row.id,{input,revision:row.revision}))
 : unwrap(http.post<ApiResponse<@@Entity@@Record>>(path,input));
export const delete@@Entity@@=(row:@@Entity@@Record)=>unwrap(http.delete<ApiResponse<string>>(path+'/'+row.id,{params:{revision:row.revision}}));
