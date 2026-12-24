extension-name = 复习
extension-description = MathStruct 网站的抽认卡和练习，到期时提问。内容从 mathstruct.org 获取。
review-title = 复习
review-card = 卡片
review-show = 视图：显示复习
review-today-command = 复习：开始今天的卡片
review-today = 今天
review-start = 开始
review-nothing = 今天没有更多卡片了。
review-next = 下一张卡片：{ $when }。
review-due = { $n } 张到期
review-open-due = { $n } 张未解决
review-new = { $n } 张新卡片
review-put-off = { $n } 张卡片已推迟
review-put-off-about = 今天的其他卡片都已完成。留下的明天会再出现。
review-put-off-ask = 现在提问
review-open = 未解决
review-collections = 合集
review-welcome = 选择你想学习的内容。你的回答保存在本设备上。
review-choose = 选择合集…
review-choose-done = 完成
review-search = 搜索合集
review-loading = 正在加载…
review-add = 添加 { $title }
review-remove = 移除 { $title }（回答会保留）
review-builds-on = 它以 { $names } 为基础。
review-add-too = 一并添加
review-new-per-day = 每天新卡片数
review-history = 你的回答
review-history-about = 本设备上有 { $n } 条记录。文件与学习应用通用，两边都可以继续。
review-export = 导出
review-import = 导入…
review-imported = 新增 { $added } 条，已有 { $known } 条。{ $differing ->
    [0] { "" }
   *[other] { $differing } 条与你的不同，保留你的。
}{ $bad ->
    [0] { "" }
   *[other] { $bad } 行无法读取。
}
review-import-failed = 无法读取文件：{ $error }
review-unreadable = { $n } 条记录来自更新的版本，未计入。
review-not-stored = 无法保存你的回答：{ $error }
review-download-failed = 无法下载：{ $error }
review-no-network = “复习”无权使用网络。请在扩展面板中允许。
review-in-0 = 今天
review-in = { $n ->
    [1] 明天
   *[other] { $n } 天后
}
review-left = 还剩 { $n }
review-is-new = 新
review-is-open = 未解决
review-is-changed = 自你上次回答后内容已更改
review-needs = 它的基础
review-hint = 提示
review-show-answer = 显示答案
review-show-solution = 显示解答
review-show-proof = 显示证明
review-hide = 不知道，先不显示
review-later = 稍后
review-how-well = 你掌握得如何？
review-grade-again = 重来
review-grade-hard = 困难
review-grade-good = 良好
review-grade-easy = 简单
review-said-not-now = 已放到最后。
review-said-hidden = 答案保持隐藏。{ $when }再次出现。
review-undo = 撤销
