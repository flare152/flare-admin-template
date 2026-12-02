<script setup lang="ts">
import { errorMessage, notifyError } from '@/api/errors';
import {ref,h,onMounted,computed} from 'vue';
import {NButton,NSpace,NInput,@@widget_imports@@NForm,NFormItem,NModal,NDataTable,NPagination,NEmpty,useMessage,useDialog,type DataTableColumns} from 'naive-ui';
import {dateTime} from '@/api/system';
import {t} from '@/i18n';
import ListPage from '@/components/ListPage/ListPage.vue';
import {useAuthStore} from '@/stores/auth';
import {list@@Entity@@,save@@Entity@@,delete@@Entity@@,type @@Entity@@Input,type @@Entity@@Record} from '@/api/@@name@@';
const title=computed(()=>t(@@title_key@@)),auth=useAuthStore(),message=useMessage(),dialog=useDialog();
const rows=ref<@@Entity@@Record[]>([]),total=ref(0),page=ref(1),keyword=ref(''),loading=ref(false),error=ref(''),show=ref(false),saving=ref(false),editing=ref<@@Entity@@Record>();
const empty=():@@Entity@@Input=>({code:'',name:'',@@js_defaults@@});
const form=ref<@@Entity@@Input>(empty());
let request=0;
async function load(){const current=++request;loading.value=true;error.value='';try{const result=await list@@Entity@@(page.value,keyword.value);if(current===request){rows.value=result.items;total.value=result.total;}}catch(e){if(current===request)error.value=errorMessage(e);}finally{if(current===request)loading.value=false;}}
function search(){page.value=1;void load();}
function edit(row?:@@Entity@@Record){editing.value=row;form.value=row?{code:row.code,name:row.name,@@edit_fields@@}:empty();show.value=true;}
async function save(){if(saving.value)return;if(!form.value.code.trim()||!form.value.name.trim()){message.warning(t('record.required'));return;}saving.value=true;try{await save@@Entity@@(form.value,editing.value);show.value=false;message.success(t('common.savedSuccess'));await load();}catch(e){notifyError(e, message.error);}finally{saving.value=false;}}
function remove(row:@@Entity@@Record){dialog.warning({title:t('record.deleteTitle'),content:t('common.deleteNamed',{name:row.name}),positiveText:t('common.delete'),negativeText:t('common.cancel'),onPositiveClick:async()=>{try{await delete@@Entity@@(row);if(rows.value.length===1 && page.value>1)page.value--;await load();message.success(t('common.deleted'));}catch(e){notifyError(e, message.error);return false;}}});}
const columns=computed<DataTableColumns<@@Entity@@Record>>(()=>[{title:t('common.code'),key:'code',minWidth:140},{title:t('common.name'),key:'name',minWidth:160},@@columns@@{title:t('common.updatedAt'),key:'updated_at',minWidth:180,render:row=>dateTime(row.updated_at)},{title:t('common.actions'),key:'actions',width:160,render:row=>h(NSpace,{},()=>[auth.hasButton('admin:@@resource@@:update')?h(NButton,{text:true,type:'primary',onClick:()=>edit(row)},()=> t('common.edit')):null,auth.hasButton('admin:@@resource@@:delete')?h(NButton,{text:true,type:'error',onClick:()=>remove(row)},()=> t('common.delete')):null])}]);
onMounted(load);
</script>
<template>
<ListPage :aria-label="title" :loading="loading" :error="error" @search="search" @reset="keyword='';search()">
<template #search><n-input v-model:value="keyword" :placeholder="t('record.searchPlaceholder')" clearable @keyup.enter="search" /></template>
<template #search-actions><n-button type="primary" :loading="loading" @click="search">{{t('common.search')}}</n-button><n-button @click="keyword='';search()">{{t('common.reset')}}</n-button><n-button quaternary :disabled="loading" @click="load">{{t('common.refresh')}}</n-button></template>
<template #actions><n-button v-if="auth.hasButton('admin:@@resource@@:create')" type="primary" @click="edit()">{{t('common.create')}}</n-button></template>
<template #table><n-data-table :columns="columns" :data="rows" flex-height :scroll-x="900" :bordered="false" :row-key="row=>row.id"><template #empty><n-empty :description="t('file.empty')" /></template></n-data-table></template>
<template #pagination><span class="list-total">{{t('common.total',{count:total})}}</span><n-pagination v-model:page="page" :item-count="total" :page-size="20" :page-slot="5" @update:page="load" /></template>
</ListPage>
<n-modal v-model:show="show" preset="card" :title="editing?t('record.edit'):t('record.createTitle')" :mask-closable="!saving" :closable="!saving" :close-on-esc="!saving" style="width:min(600px,94vw)">
<n-form label-placement="top" :disabled="saving" @submit.prevent="save">
<n-form-item :label="t('common.code')"><n-input v-model:value="form.code" maxlength="64" :placeholder="t('record.codePlaceholder')" /></n-form-item>
<n-form-item :label="t('common.name')"><n-input v-model:value="form.name" maxlength="128" :placeholder="t('record.namePlaceholder')" /></n-form-item>
@@form_fields@@
<n-space justify="end"><n-button :disabled="saving" @click="show=false">{{t('common.cancel')}}</n-button><n-button type="primary" attr-type="submit" :loading="saving">{{t('common.save')}}</n-button></n-space>
</n-form></n-modal>
</template>
