import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  CaptureTextRequest, CaptureUrlRequest, CaptureFileRequest, ListRequest,
  UpdateRequest, ConfirmRequest, MutationRequest, SearchRequest, PolicyRequest, AiRequest,
  MaterialDto, MaterialPage, PolicySnapshot, StatusDto, OriginalInfo, CommandRequest,
  CommandResponse, CommandError, MaterialChanged,
  TaskItemDto, TaskMutationRequest, CreateTaskRequest,
  StorageCommand, StorageResult,
} from '../../../bindings/types';
export type { MaterialDto, MetadataDto, PolicyDto, ActionInput, CommandError } from '../../../bindings/types';

export interface VemiApi {
  storage(command: StorageCommand): Promise<StorageResult>;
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
  listTasks(): Promise<TaskItemDto[]>;
  mutateTask(r: TaskMutationRequest): Promise<MaterialDto>;
  createTask(r: CreateTaskRequest): Promise<MaterialDto>;
  getStoragePolicy(id: string): Promise<PolicySnapshot>;
  setStoragePolicy(r: PolicyRequest): Promise<MaterialDto>;
  requestAiProcessing(r: AiRequest): Promise<MaterialDto>;
  inspectOriginal(id: string): Promise<OriginalInfo>;
  status(): Promise<StatusDto>;
  subscribe(changed: () => void, failed: (error: CommandError) => void): Promise<UnlistenFn[]>;
}
export function localError(error: unknown): CommandError {
  if (typeof error === 'object' && error !== null && 'code' in error && 'message' in error && typeof error.message === 'string') {
    const messages: Record<CommandError['code'], string> = {
      not_found: 'Материал не найден. Обновите список.',
      invalid: 'Не удалось сохранить: проверьте название, ссылку и длину полей. Файлы должны быть не больше 32 МБ.',
      conflict: 'Материал изменился в другом месте. Ваш черновик сохранён. Загрузите сохранённую версию через «Другие действия».',
      storage: 'Не удалось прочитать или записать хранилище. Проверьте свободное место и доступ к папке. Черновик сохранён.',
      corrupt: 'В хранилище найдены повреждённые данные. Не удаляйте исходные файлы; проверьте хранилище в настройках.',
      missing_original: 'Оригинальный файл сейчас недоступен. Запись о материале сохранена.',
      permission_denied: 'Нет разрешения на эту операцию. Проверьте доступ к файлу.',
      not_supported: 'Эта возможность пока недоступна в текущей версии.',
      cancelled: 'Выбор отменён.',
    };
    const code = error.code as CommandError['code'];
    if (Object.hasOwn(messages, code)) return { code, message: messages[code] };
  }
  return { code: 'storage', message: 'Локальное хранилище недоступно. Запустите Vemi Desktop и повторите операцию.' };
}
type ResponseData = { [R in CommandResponse as R['type']]: R['data'] };
export class TauriApi implements VemiApi {
  storage(command: StorageCommand) { return this.storageTransport('vemi_storage_command', { command }); }
  constructor(private transport = invoke<CommandResponse>, private storageTransport = invoke<StorageResult>) {}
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
  listTasks() { return this.call({ command: 'list_tasks' }, 'tasks'); }
  mutateTask(payload: TaskMutationRequest) { return this.call({ command: 'mutate_task', payload }, 'material'); }
  createTask(payload: CreateTaskRequest) { return this.call({ command: 'create_task', payload }, 'material'); }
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
