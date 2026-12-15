import { Shapes } from 'lucide-react'
import { defaultTopicIcon, type TopicStyle } from '../desktop/topic-types'
import { topicIcons } from './topic-icons'
import './topic-types.css'

const icons = new Map(topicIcons.map(({ id, Icon }) => [id, Icon]))

export function TopicSymbol({
  typeKey,
  styles,
  size = 16,
}: {
  typeKey: string
  styles: TopicStyle[]
  size?: number
}) {
  const style = styles.find((item) => item.key === typeKey)
  const Icon = icons.get(style?.icon ?? defaultTopicIcon(typeKey)) ?? Shapes
  return <Icon className="topic-icon" size={size} data-color={style?.color ?? 'accent'} aria-hidden />
}
export function typeSelectIcons(styles: TopicStyle[], selected: string) {
  const render = (key: string) =>
    key && key !== 'all' && key !== 'custom-new' ? (
      <TopicSymbol typeKey={key} styles={styles} size={15} />
    ) : null
  return { leadingIcon: render(selected), optionIcon: render }
}
