import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  CaptureTextRequest, CaptureUrlRequest, CaptureFileRequest, ListRequest,
  UpdateRequest, ConfirmRequest, MutationRequest, SearchRequest, PolicyRequest, AiRequest,
  MaterialDto, MaterialPage, PolicySnapshot, StatusDto, OriginalInfo, CommandRequest,
  CommandResponse, CommandError, MaterialChanged,
} from '../../../bindings/types';
export type { MaterialDto, MetadataDto, PolicyDto, ActionInput, CommandError } from '../../../bindings/types';

export interface VemiApi {
  captureText(r: CaptureTextRequest): Promise<MaterialDto>;
  captureUrl(r: CaptureUrlRequest): Promise<MaterialDto>;
  captureFile(r: CaptureFileRequest): Promise<MaterialDto>;
  getMaterial(id: string): Promise<MaterialDto>;
  listMaterials(r: ListRequest): Promise<MaterialPage>;
  updateMaterial(r: UpdateRequest): Promise<MaterialDto>;
  deleteMaterial(r: MutationRequest): Promise<MaterialDto>;
  confirmMaterial(r: ConfirmRequest): Promise<MaterialDto>;
  reanalyzeMaterial(r: MutationRequest): Promise<MaterialDto>;
  searchMaterials(r: SearchRequest): Promise<MaterialPage>;
  getStoragePolicy(id: string): Promise<PolicySnapshot>;
  setStoragePolicy(r: PolicyRequest): Promise<MaterialDto>;
  requestAiProcessing(r: AiRequest): Promise<MaterialDto>;
  inspectOriginal(id: string): Promise<OriginalInfo>;
  status(): Promise<StatusDto>;
  subscribe(changed: () => void, failed: (error: CommandError) => void): Promise<UnlistenFn[]>;
}
export function localError(error: unknown): CommandError {
  if (typeof error === 'object' && error !== null && 'code' in error && 'message' in error && typeof error.message === 'string') {
    return error as CommandError;
  }
  return { code: 'storage', message: 'Локальное хранилище недоступно. Запустите Vemi Desktop и повторите операцию.' };
}
type ResponseData = { [R in CommandResponse as R['type']]: R['data'] };
export class TauriApi implements VemiApi {
  constructor(private transport = invoke<CommandResponse>) {}
  private async call<K extends keyof ResponseData>(request: CommandRequest, type: K): Promise<ResponseData[K]> {
    const response = await this.transport('vemi_command', { request });
    if (response.type !== type) throw { code: 'invalid', message: 'Версия приложения и данных не совпадает.' } satisfies CommandError;
    return response.data as ResponseData[K];
  }
  captureText(payload: CaptureTextRequest) { return this.call({ command: 'capture_text', payload }, 'material'); }
  captureUrl(payload: CaptureUrlRequest) { return this.call({ command: 'capture_url', payload }, 'material'); }
  captureFile(payload: CaptureFileRequest) { return this.call({ command: 'capture_file', payload }, 'material'); }
  getMaterial(id: string) { return this.call({ command: 'get_material', payload: { id } }, 'material'); }
  listMaterials(payload: ListRequest) { return this.call({ command: 'list_materials', payload }, 'materials'); }
  updateMaterial(payload: UpdateRequest) { return this.call({ command: 'update_material', payload }, 'material'); }
  deleteMaterial(payload: MutationRequest) { return this.call({ command: 'delete_material', payload }, 'material'); }
  confirmMaterial(payload: ConfirmRequest) { return this.call({ command: 'confirm_material', payload }, 'material'); }
  reanalyzeMaterial(payload: MutationRequest) { return this.call({ command: 'reanalyze_material', payload }, 'material'); }
  searchMaterials(payload: SearchRequest) { return this.call({ command: 'search_materials', payload }, 'materials'); }
  getStoragePolicy(id: string) { return this.call({ command: 'get_storage_policy', payload: { id } }, 'policy'); }
  setStoragePolicy(payload: PolicyRequest) { return this.call({ command: 'set_storage_policy', payload }, 'material'); }
  requestAiProcessing(payload: AiRequest) { return this.call({ command: 'request_ai_processing', payload }, 'material'); }
  inspectOriginal(id: string) { return this.call({ command: 'inspect_original', payload: { id } }, 'original'); }
  status() { return this.call({ command: 'status' }, 'status'); }
  async subscribe(changed: () => void, failed: (error: CommandError) => void) {
    const handlers: UnlistenFn[] = [];
    try {
      handlers.push(await listen<MaterialChanged>('material:changed', changed));
      handlers.push(await listen<CommandError>('error', e => failed(e.payload)));
      return handlers;
    } catch (error) { handlers.forEach(fn => fn()); throw error; }
  }
}
