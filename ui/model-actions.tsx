import { Download, Link2, Trash2 } from 'lucide-react'
import type { Model } from '../desktop/domain'
import { t } from '../desktop/i18n'
import type { ModelInfo } from '../speech/models'
import { IconButton, Modal, act, call, modelNames, modelSize, toast } from './common'

export type ModelRemoval = ModelInfo | 'cuda'

export function ModelInstallButton({ id, detached }: { id: Model; detached?: boolean }) {
  const action = detached ? t('Подключить', 'Connect') : t('Скачать', 'Download')
  return (
    <button
      className="secondary"
      aria-label={action + ' ' + modelNames[id]}
      onClick={act({ op: 'install', id })}
    >
      {detached ? <Link2 size={15} /> : <Download size={15} />}
      {action}
    </button>
  )
}

export function ModelRemoveButton({
  info,
  disabled,
  remove,
}: {
  info: ModelInfo
  disabled: boolean
  remove: (model: ModelRemoval) => void
}) {
  const action = info.borrowed
    ? t('Убрать из Resona Test · ', 'Remove from Resona Test · ')
    : t('Удалить с устройства ', 'Remove from device · ')
  return (
    <IconButton label={action + modelNames[info.id]} disabled={disabled} onClick={() => remove(info)}>
      <Trash2 size={15} />
    </IconButton>
  )
}

function removalCopy(model: ModelRemoval) {
  if (model === 'cuda')
    return {
      title: t('Переместить CUDA в корзину?', 'Move CUDA to trash?'),
      detail: t(
        'Resona продолжит расшифровывать встречи через Vulkan или на процессоре.',
        'Resona will continue transcribing meetings with Vulkan or the CPU.',
      ),
      toast: t('CUDA перемещена в корзину', 'CUDA moved to trash'),
    }
  if (model.borrowed)
    return {
      title: t('Убрать модель из Resona Test?', 'Remove model from Resona Test?'),
      detail: t(
        'Файл останется в основной Resona. Чтобы освободить место на диске, удалите модель в разделе «Голос» основной Resona.',
        'The file stays in the regular Resona app. To free disk space, remove the model in that app’s Voice settings.',
      ),
      toast: t('Модель отключена в Resona Test', 'Model disconnected in Resona Test'),
    }
  return {
    title: t('Переместить модель в корзину?', 'Move model to trash?'),
    detail: t(
      'Записи и тексты сохранятся. Модель можно скачать снова.',
      'Recordings and transcripts will stay here. You can download the model again.',
    ),
    toast: t('Модель перемещена в корзину', 'Model moved to trash'),
  }
}

export function ModelRemovalDialog({
  model,
  close,
  onRemoved,
}: {
  model: ModelRemoval
  close: () => void
  onRemoved: () => void
}) {
  const copy = removalCopy(model)
  const borrowed = model !== 'cuda' && model.borrowed
  async function confirm() {
    close()
    const id = model === 'cuda' ? model : model.id
    if (await call<boolean>({ op: 'removeModel', id, borrowed })) {
      onRemoved()
      toast(copy.toast)
    }
  }
  return (
    <Modal title={copy.title} close={close}>
      <p className="hint">
        {model === 'cuda' ? 'NVIDIA CUDA' : modelNames[model.id] + ' · ' + modelSize(model.bytes)}
        <br />
        {copy.detail}
      </p>
      <div className="actions">
        <button className="secondary" onClick={close}>
          {t('Отменить', 'Cancel')}
        </button>
        <button className="primary danger" onClick={confirm}>
          {borrowed ? t('Убрать из Test', 'Remove from Test') : t('В корзину', 'Move to trash')}
        </button>
      </div>
    </Modal>
  )
}
