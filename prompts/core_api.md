Lepus 标准库 std::core API 参考（人工维护，函数体省略，按签名调用；类型方法归并在大括号内）：
  // 查询 T 在当前 Lepus 值存储中的字节数；不访问对象，也不返回动态分配占用。
  fn rawSize<T>() -> int64
  // 读取一行标准输入，保留空格，去掉 LF/CRLF；EOF 返回空串，空行也返回空串。
  fn readLine() -> String
  // 最多读取 N 行，以 LF 连接，结果不额外追加换行；EOF 提前结束。
  fn readLines(int32 N) -> String
  // 接受默认整数实参的多行输入重载，检查后转为 int32 行数。
  fn readLines(int64 N) -> String
  // 向零截断为 int32；非有限数或截断后越界返回 None。
  fn toInt32(float64 value) -> Option<int32>
  // 向零截断为 int32；非有限数或截断后越界返回 None。
  fn toInt32(float32 value) -> Option<int32>
  // 向零截断为 int64，非有限数或截断后越界时报错。
  fn toInt64(float64 value) -> int64
  // 向零截断为 int64，非有限数或截断后越界时报错。
  fn toInt64(float32 value) -> int64
  // 按 IEEE 754 binary32 输出 4 个字节。
  fn float32ToBytes(float32 value, bool bigEndian) -> List<uint8>
  // 默认小端编码。
  fn float32ToBytes(float32 value) -> List<uint8>
  // 读取列表前 4 字节，不足则返回 None。
  fn bytesToFloat32(List<uint8> bytes, bool bigEndian) -> Option<float32>
  // 默认小端列表解码。
  fn bytesToFloat32(List<uint8> bytes) -> Option<float32>
  // 从固定数组或指针读取前 4 字节；调用者保证 count 为有效长度。
  fn bytesToFloat32(uint8 &const bytes, int64 count, bool bigEndian) -> Option<float32>
  // 默认小端固定数组解码。
  fn bytesToFloat32(uint8 &const bytes, int64 count) -> Option<float32>
  // 从运行时数组读取，自动获取长度。
  fn bytesToFloat32(uint8 bytes[], bool bigEndian) -> Option<float32>
  // 默认小端运行时数组解码。
  fn bytesToFloat32(uint8 bytes[]) -> Option<float32>
  // 写入数组前 4 项；容量不足返回 false，数组保持不变。
  fn float32ToBytes(float32 value, uint8 &mut bytes, int64 count, bool bigEndian) -> bool
  // 默认小端固定数组编码。
  fn float32ToBytes(float32 value, uint8 &mut bytes, int64 count) -> bool
  // 编码到运行时数组的可变引用，自动获取容量；调用时传入 &array。
  fn float32ToBytes(float32 value, uint8[] &mut bytes, bool bigEndian) -> bool
  // 默认小端运行时数组编码；调用时传入 &array。
  fn float32ToBytes(float32 value, uint8[] &mut bytes) -> bool
  // 按 IEEE 754 binary64 输出 8 个字节。
  fn float64ToBytes(float64 value, bool bigEndian) -> List<uint8>
  // 默认小端编码。
  fn float64ToBytes(float64 value) -> List<uint8>
  // 读取列表前 8 字节，不足则返回 None。
  fn bytesToFloat64(List<uint8> bytes, bool bigEndian) -> Option<float64>
  // 默认小端列表解码。
  fn bytesToFloat64(List<uint8> bytes) -> Option<float64>
  // 从固定数组或指针读取前 8 字节；调用者保证 count 为有效长度。
  fn bytesToFloat64(uint8 &const bytes, int64 count, bool bigEndian) -> Option<float64>
  // 默认小端固定数组解码。
  fn bytesToFloat64(uint8 &const bytes, int64 count) -> Option<float64>
  // 从运行时数组读取，自动获取长度。
  fn bytesToFloat64(uint8 bytes[], bool bigEndian) -> Option<float64>
  // 默认小端运行时数组解码。
  fn bytesToFloat64(uint8 bytes[]) -> Option<float64>
  // 写入数组前 8 项；容量不足返回 false，数组保持不变。
  fn float64ToBytes(float64 value, uint8 &mut bytes, int64 count, bool bigEndian) -> bool
  // 默认小端固定数组编码。
  fn float64ToBytes(float64 value, uint8 &mut bytes, int64 count) -> bool
  // 编码到运行时数组的可变引用，自动获取容量；调用时传入 &array。
  fn float64ToBytes(float64 value, uint8[] &mut bytes, bool bigEndian) -> bool
  // 默认小端运行时数组编码；调用时传入 &array。
  fn float64ToBytes(float64 value, uint8[] &mut bytes) -> bool
  // 中止统一使用 std::core::panic，编译器与运行时通过 `__std_panic` 执行停机。
  fn assert(bool condition)
  fn assert(bool condition, String message)
  fn assert(bool condition, int64 line)
  fn assert(bool condition, String message, int64 line)
  // 将错误类型固定为 std::core::Error 的透明结果别名。
  type alias StdResult<T> = Result<T, Error>
  // 判断盒子是否保存精确的 T 类型，不比较公开整数编号。
  fn isType<T>(Any &const value) -> bool
  // 类型匹配时复制拥有值；不匹配或空盒子返回 None。
  fn tryGet<T>(Any &const value) -> Option<T>
  // 安全借用只读值或兼容接口，引用不得超过盒子的寿命。
  fn tryGetReference<T>(Any &const value) -> Option<T &const>
  // 安全借用可写值或兼容接口，要求盒子可写。
  fn tryGetMut<T>(Any &mut value) -> Option<T &mut>
  // 返回字符串的完整 UTF-8 字节副本，不执行字符边界索引。
  fn stringBytes(String text) -> List<uint8>
  // 取得原始分配中的裸地址，允许未初始化及尾后位置，不检测元素类型。
  unsafe fn barePointer<T>(RawPtr<T> pointer) -> BarePtr<T>
  // 将数值字节地址解释为裸指针，不验证类型、初始化状态或可解引用性。
  unsafe fn pointerFromAddress<T>(int64 address) -> BarePtr<T>
  // 将裸地址解释为可变引用；调用者负责布局、对齐、初始化和所有权正确性。
  unsafe fn dereference<T>(BarePtr<T> pointer) -> T &mut
  // 按字节复制完整范围；不检测类型或处理资源所有权，非零范围必须有效且不重叠。
  unsafe fn memcpy<T,U>(BarePtr<T> destination, BarePtr<U> source, int64 bytes)
  // 按字节填充完整范围；不检测类型或清理旧值，调用者负责资源与初始化状态。
  unsafe fn memset<T>(BarePtr<T> destination, uint8 value, int64 bytes)
  // 在原始槽位就地接管一个完整值，目标必须未初始化。
  unsafe fn initAt<T>(RawPtr<T> pointer, T value)
  // 从已初始化槽位取得独立副本；需要调用方保证指针与存储寿命有效。
  unsafe fn readAt<T>(RawPtr<T> pointer) -> T
  // 借出已初始化元素；调用方必须保证引用不超过原始存储的有效寿命。
  unsafe fn borrowAt<T>(RawPtr<T> pointer) -> T &mut
  // 在一次同步回调内可写地借用槽位。回调结束时释放借用，期间禁止移出、搬移或关闭存储。
  unsafe fn withBorrowAt<T>(RawPtr<T> pointer, void fn(T &mut) use)
  // 移出已初始化槽位；成功后原槽位不再持有元素。
  unsafe fn takeAt<T>(RawPtr<T> pointer) -> T
  // 清理恰好一个已初始化元素，保留原始容量。
  unsafe fn dropAt<T>(RawPtr<T> pointer)
  // 验证移动范围后逐元素转移所有权，目标范围必须全部未初始化且不重叠。
  unsafe fn relocateNonOverlapping<T>(RawPtr<T> destination, RawPtr<T> source, int64 count)
  // 将实现 IterNext 的值装入独立游标。
  fn fromState<T,S>(S state) -> Iter<T>
  // 复制语言迭代器值，建立可组合的独立游标。
  fn fromIterator<T,S : Iterator<T>>(S source) -> Iter<T>
  // 从列表创建独立值迭代器。
  fn fromList<T>(List<T> values) -> Iter<T>
  // 按起止值和步长建立惰性整数迭代器。
  fn intIter(int64 start, int64 stop, int64 step) -> Iter<int64>
  // 按起止值和步长建立惰性整数迭代器。
  fn intIter(int64 start, int64 stop) -> Iter<int64>
  // map 迭代操作，保持 Lepus 值复制和作用域清理。
  fn map<T,U>(Iter<T> source, U fn(T) callback) -> Iter<U>
  // filter 迭代操作，保持 Lepus 值复制和作用域清理。
  fn filter<T>(Iter<T> source, bool fn(T) predicate) -> Iter<T>
  // filterMap 迭代操作，保持 Lepus 值复制和作用域清理。
  fn filterMap<T,U>(Iter<T> source, Option<U> fn(T) callback) -> Iter<U>
  // mapWhile 迭代操作，保持 Lepus 值复制和作用域清理。
  fn mapWhile<T,U>(Iter<T> source, Option<U> fn(T) callback) -> Iter<U>
  // takeWhile 迭代操作，保持 Lepus 值复制和作用域清理。
  fn takeWhile<T>(Iter<T> source, bool fn(T) predicate) -> Iter<T>
  // skipWhile 迭代操作，保持 Lepus 值复制和作用域清理。
  fn skipWhile<T>(Iter<T> source, bool fn(T) predicate) -> Iter<T>
  // take 迭代操作，保持 Lepus 值复制和作用域清理。
  fn take<T>(Iter<T> source, int64 amount) -> Iter<T>
  // skip 迭代操作，保持 Lepus 值复制和作用域清理。
  fn skip<T>(Iter<T> source, int64 amount) -> Iter<T>
  // chain 迭代操作，保持 Lepus 值复制和作用域清理。
  fn chain<T>(Iter<T> left, Iter<T> right) -> Iter<T>
  // zip 迭代操作，保持 Lepus 值复制和作用域清理。
  fn zip<T,U>(Iter<T> left, Iter<U> right) -> Iter<(T,U)>
  // enumerate 迭代操作，保持 Lepus 值复制和作用域清理。
  fn enumerate<T>(Iter<T> source) -> Iter<(int64,T)>
  // stepBy 迭代操作，保持 Lepus 值复制和作用域清理。
  fn stepBy<T>(Iter<T> source, int64 step) -> Iter<T>
  // fuse 迭代操作，保持 Lepus 值复制和作用域清理。
  fn fuse<T>(Iter<T> source) -> Iter<T>
  // inspect 迭代操作，保持 Lepus 值复制和作用域清理。
  fn inspect<T>(Iter<T> source, void fn(T) action) -> Iter<T>
  // cycle 迭代操作，保持 Lepus 值复制和作用域清理。
  fn cycle<T>(Iter<T> source) -> Iter<T>
  // scan 迭代操作，保持 Lepus 值复制和作用域清理。
  fn scan<T,A,U>(Iter<T> source, A initial, Option<U> fn(A &mut, T) callback) -> Iter<U>
  // collect 迭代操作，保持 Lepus 值复制和作用域清理。
  fn collect<T>(Iter<T> source) -> List<T>
  // fold 迭代操作，保持 Lepus 值复制和作用域清理。
  fn fold<T,A>(Iter<T> source, A initial, A fn(A, T) callback) -> A
  // tryFold 迭代操作，保持 Lepus 值复制和作用域清理。
  fn tryFold<T,A,E>(Iter<T> source, A initial, Result<A,E> fn(A, T) callback) -> Result<A,E>
  // findMap 迭代操作，保持 Lepus 值复制和作用域清理。
  fn findMap<T,U>(Iter<T> source, Option<U> fn(T) callback) -> Option<U>
  // sameItems 迭代操作，保持 Lepus 值复制和作用域清理。
  fn sameItems<T>(Iter<T> left, Iter<T> right) -> bool
  // rev 迭代操作，保持 Lepus 值复制和作用域清理。
  fn rev<T>(Iter<T> source) -> Iter<T>
  // peekingTakeWhile 迭代操作，保持 Lepus 值复制和作用域清理。
  fn peekingTakeWhile<T>(Iter<T> source, bool fn(T) predicate) -> (Iter<T>,Iter<T>)
  // count 迭代操作，保持 Lepus 值复制和作用域清理。
  fn countIter<T>(Iter<T> &mut source) -> int64
  // nth 迭代操作，保持 Lepus 值复制和作用域清理。
  fn nth<T>(Iter<T> &mut source, int64 index) -> Option<T>
  // last 迭代操作，保持 Lepus 值复制和作用域清理。
  fn last<T>(Iter<T> &mut source) -> Option<T>
  // all 迭代操作，保持 Lepus 值复制和作用域清理。
  fn all<T>(Iter<T> &mut source, bool fn(T) predicate) -> bool
  // any 迭代操作，保持 Lepus 值复制和作用域清理。
  fn any<T>(Iter<T> &mut source, bool fn(T) predicate) -> bool
  // find 迭代操作，保持 Lepus 值复制和作用域清理。
  fn find<T>(Iter<T> &mut source, bool fn(T) predicate) -> Option<T>
  // forEach 迭代操作，保持 Lepus 值复制和作用域清理。
  fn forEach<T>(Iter<T> &mut source, void fn(T) action)
  // listIntoIter 迭代操作，保持 Lepus 值复制和作用域清理。
  fn listIntoIter<T>(List<T> &mut source) -> Iter<T>
  // 借用列表，不复制元素，next 返回只读引用。
  fn listIter<T>(List<T> &const source) -> Iter<T &const>
  // 借用可写列表，next 返回可写引用。
  fn listIterMut<T>(List<T> &mut source) -> Iter<T &mut>
  // setIntoIter 迭代操作。
  fn setIntoIter<T>(Set<T> &mut source) -> Iter<T>
  // 借用集合建立迭代器：把元素快照进迭代器状态，来源集合保持不变。
  fn setIter<T>(Set<T> &const source) -> Iter<T>
  // mapIntoIter 迭代操作。
  fn mapIntoIter<K,V>(Map<K,V> &mut source) -> Iter<Pair<K,V>>
  // 借用映射建立迭代器：把 Pair<K,V> 键值对快照进迭代器状态，来源映射保持不变。
  fn mapIter<K,V>(Map<K,V> &const source) -> Iter<Pair<K,V>>
  // fromSpan 迭代操作。
  fn fromSpan<T>(T &const source, int64 length) -> Iter<T &const>
  // chars 迭代操作。
  fn chars(String source) -> Iter<char>
  // repeat 迭代操作。
  fn repeat<T>(T value) -> Iter<T>
  // 按键分组，保留每组中元素的来源顺序。消费有限游标。
  fn groupBy<T,K>(Iter<T> source, K fn(T) key_of) -> Map<K,List<T>>
  // 按正长度惰性分块，保留最后的非空短块。长度小于一时触发断言。
  fn chunk<T>(Iter<T> source, int64 length) -> Iter<List<T>>
  // 以给定初始值创建原子槽。
  static fn create(T value) -> Atomic<T>
  // 读取当前值。
  fn load() -> T
  // 写入新值。
  fn store(T value)
  // 写入新值并返回旧值。
  fn swap(T value) -> T
  // 整数槽原子加并返回旧值；非 int64 槽由运行时拒绝。
  fn fetchAdd(int64 delta) -> int64
  // 整数槽比较并交换；成功返回 true。
  fn compareExchange(int64 expected, int64 desired) -> bool
  // 共享槽标识。
  fn id() -> int64
  // 读取当前受保护值的副本。
  fn get() -> T
  // 释放读锁。
  fn drop()
  // 读取当前受保护值的副本。
  fn get() -> T
  // 写回受保护值。
  fn set(T value)
  // 释放写锁。
  fn drop()
  // 创建读写锁保护的共享值。
  static fn create(T value) -> RwLock<T>
  // 取得读守卫。
  fn read() -> ReadGuard<T>
  // 取得写守卫。
  fn write() -> WriteGuard<T>
  // 在读锁下执行闭包，返回闭包结果。
  fn withRead<R>(R fn(T &const) action) -> R
  // 在写锁下执行闭包，并把闭包结束后的值写回共享槽。
  fn withWrite<R>(R fn(T &mut) action) -> R
  // 创建互斥锁保护的共享值。
  static fn create(T value) -> Mutex<T>
  // 取得独占守卫。
  fn lock() -> WriteGuard<T>
  // 在独占锁下执行闭包，并把闭包结束后的值写回共享槽。
  fn withLock<R>(R fn(T &mut) action) -> R
  // 带超时接收，负一表示无限等待。
  fn receiveFor(int64 millis) -> Receive<T>
  // 阻塞接收。
  fn receive() -> Receive<T>
  // 尝试接收，不等待。
  fn tryReceive() -> Receive<T>
  // 关闭通道。
  fn close()
  // 创建有界多生产者多消费者通道，容量必须为正。
  fn channel<T>(int64 capacity) -> (Sender<T>, Receiver<T>)
  // 等待任务结束并返回结果；重复等待由运行时拒绝。
  fn join() -> T
  // 请求任务协作停止。
  fn cancel()
  // 查询任务是否已经结束。
  fn isFinished() -> bool
  // 放弃等待结果；线程资源在进程结束时统一回收。
  fn detach()
  // 启动一个无参静态任务，返回可等待的结果句柄。
  fn spawn<T>(T fn() work) -> Task<T>
  // 当前任务是否收到停止请求。
  fn stopRequested() -> bool
  // 可取消睡眠，负毫秒报错；成功返回 READY。
  fn sleepFor(int64 millis) -> int64
  // 启动一个带初始参数的静态任务，返回可等待的结果句柄。
  fn spawnWith<T,A>(A argument, T fn(A) work) -> Task<T>

  opcode String {
    // 返回 UTF-8 文本的字节长度。
    fn length() -> int64
    // 返回 UTF-8 字节数，与 length 一致。
    fn size() -> int64
    // 返回字节数，不包含终止零字节。
    fn byteLength() -> int64
    // 当前可复用的字节容量，不包含终止零字节。
    fn capacity() -> int64
    // 分配器允许的最大缓冲区容量，其他存活内存仍可能使申请失败。
    fn maxCapacity() -> int64
    // 预留至少 bytes 字节；不足时几何增长，已有内容保持不变。
    fn reserve(int64 bytes)
    // 原地追加文本字节，保留容量并允许向自身追加。
    fn append(String text)
    // 清空有效字节，保留容量供后续追加复用。
    fn clear()
    // 按字节截短，超出现有长度时保持原值；保留容量，不进行 UTF-8 重编码。
    fn truncate(int64 bytes)
    // 是否为空字符串。
    fn isEmpty() -> bool
    // 是否仅含 ASCII 空白；空字符串也返回 true。
    fn isBlank() -> bool
    // 是否为非空 ASCII 十进制数字串。
    fn isDigit() -> bool
    // 是否为非空 ASCII 字母串。
    fn isAlpha() -> bool
    // 是否为非空 ASCII 字母数字串。
    fn isAlnum() -> bool
    // 所有字节是否均小于 128；空串返回 true。
    fn isAscii() -> bool
    // 严格解码 UTF-8 后的 Unicode 码点数，非字素簇数。
    fn charLength() -> int64
    // 从 start 字节起搜索，未找到返回 -1；负起点按零处理。
    fn indexOf(String text, int64 start = 0) -> int64
    // 从 start 字节向前搜索，负起点表示从末尾开始。
    fn lastIndexOf(String text, int64 start = 0 - 1) -> int64
    // 是否包含指定字节序列；空搜索串总是匹配。
    fn contains(String text) -> bool
    // 是否以指定文本开头；空前缀总是匹配。
    fn startsWith(String text) -> bool
    // 是否以指定文本结尾；空后缀总是匹配。
    fn endsWith(String text) -> bool
    // 统计不重叠匹配数；空搜索串返回字节数加一。
    fn count(String text) -> int64
    // 按字节字典序比较，返回 -1、0 或 1。
    fn compare(String text) -> int64
    // 读取字节，越界返回 None。
    fn byteAt(int64 index) -> Option<uint8>
    // 按字节起点及长度截取，越界截断，负起点按零，负长度表示至末尾。
    fn substring(int64 start, int64 count = 0 - 1) -> String
    // 按半开字节范围截取；结束不大于起点时返回空串。
    fn slice(int64 start, int64 end) -> String
    // 取前 count 字节，负数按零。
    fn left(int64 count) -> String
    // 取后 count 字节，负数按零，超出长度取全部。
    fn right(int64 count) -> String
    // 去除两端 ASCII 空白，保留内部文本。
    fn trim() -> String
    // 去除起始 ASCII 空白。
    fn trimStart() -> String
    // 去除末尾 ASCII 空白。
    fn trimEnd() -> String
    // 将 ASCII 大写字母转小写，其他字节保持原样。
    fn toLower() -> String
    // 将 ASCII 小写字母转大写，其他字节保持原样。
    fn toUpper() -> String
    // 替换第一个精确匹配；空搜索串保持原值。
    fn replaceFirst(String before, String after) -> String
    // 替换全部不重叠精确匹配；空搜索串保持原值。
    fn replaceAll(String before, String after) -> String
    // 替换全部不重叠匹配，与 replaceAll 一致。
    fn replace(String before, String after) -> String
    // 重复 count 次，零次返回空串，负数报错。
    fn repeat(int64 count) -> String
    // 按 Unicode 码点反转，保持每个 UTF-8 编码完整。
    fn reverse() -> String
    // 按字节目标长度向左循环填充；空填充串保持原值。
    fn padStart(int64 length, String fill = " ") -> String
    // 按字节目标长度向右循环填充；空填充串保持原值。
    fn padEnd(int64 length, String fill = " ") -> String
    // 仅去除匹配的起始前缀一次。
    fn removePrefix(String prefix) -> String
    // 仅去除匹配的末尾后缀一次。
    fn removeSuffix(String suffix) -> String
    // 在截断到有效范围的字节位置插入文本，返回新值。
    fn insert(int64 index, String text) -> String
    // 移除指定字节段；负长度表示删除余下全部。
    fn remove(int64 start, int64 count = 0 - 1) -> String
    // 按 Unicode 码点截取，严格验证 UTF-8，不按字素簇处理。
    fn utf8Substring(int64 start, int64 count = 0 - 1) -> String
    // 读取一个完整 Unicode 码点，越界返回 None。
    fn charAt(int64 index) -> Option<String>
    // 按精确分隔文本分割，默认保留空项；空分隔符按 UTF-8 码点分割。
    fn split(String separator, bool keepEmpty = true) -> List<String>
    // 按连续 ASCII 空白分词并忽略空项。
    fn splitWhitespace() -> List<String>
    // 按 LF、CRLF 或 CR 分行，默认保留空行和末尾空项。
    fn lines(bool keepEmpty = true) -> List<String>
    // 严格按 UTF-8 Unicode 码点拆分，空串产生空列表。
    fn unicodeChars() -> List<String>
    // 导出独立字节列表，修改列表不影响原字符串。
    fn bytes() -> List<uint8>
    // 以当前字符串为分隔符连接值列表，空列表返回空串。
    fn join(List<String> items) -> String
    // 返回两段文本的连接，不修改当前值。
    fn concat(String text) -> String
    // 返回在当前值前添加文本的新字符串。
    fn prepend(String text) -> String
    // 返回供开发时检查的结构化文本；不作为持久化格式。
    fn debug() -> String
    // 返回可直接显示给用户的错误说明。
    fn toString() -> String
  }

  trait Debug {
    // 开发时的结构化显示协议；输出格式不保证跨版本稳定。
  }

  trait Error {
    // 标准库错误的统一接口；诊断文本保留具体失败原因。
  }

  struct MessageError {
    // 只有文本诊断时使用的标准错误对象，消息按值独立拥有。
    // 返回原始诊断文本。
    fn toString() -> String
    // 从诊断文本构造拥有独立消息的错误。
    static fn from(String text) -> MessageError
  }

  opcode File {
    // LEPUS_MCU_OMIT_BEGIN
    // 写入文本，格式参数沿用 print 的规则。
    fn print(String text) -> int64
    // 写入文本并追加一个 LF 换行。
    fn println(String text = "") -> int64
    fn branch() -> TryBranch<T, R>
    fn intoBranch() -> TryBranch<T, R>
    static fn fromResidual(R residual) -> F
  }

  enum TryBranch {
    // 成功继续求值，失败携带传播载荷退出当前函数。
  }

  struct ErrorResidual {
    // Result 的错误载荷，保留错误与缺失两类传播的区别。
  }

  enum NoneResidual {
    // Option 的无值传播载荷。
  }

  trait Try {
    // 只读拆分传播值。
  }

  trait TryMove {
    // 移动拥有值后拆分传播值。
  }

  trait FromResidual {
    // 编译期静态接收协议，F 必须是实现类型自身。
  }

  enum Option {
    fn branch() -> TryBranch<T, NoneResidual>
    fn intoBranch() -> TryBranch<T, NoneResidual>
    static fn fromResidual(NoneResidual residual) -> Option<T>
    fn isValue() -> bool
    fn isNone() -> bool
    // 转移整个结果并取出成功载荷；源结果随后不可使用。
    fn take() -> T
    fn unwrap() -> T
    fn unwrapOr(T fallback) -> T
    fn expect(String message) -> T
    fn transform(T fn(T) mapper) -> Option<T>
    fn andThen(Option<T> fn(T) mapper) -> Option<T>
  }

  enum Result {
    fn branch() -> TryBranch<T, ErrorResidual<E>>
    fn intoBranch() -> TryBranch<T, ErrorResidual<E>>
    static fn fromResidual(ErrorResidual<E> residual) -> Result<T,E>
    fn ok() -> Option<T>
    fn isOk() -> bool
    fn isErr() -> bool
    // 转移整个结果并取出成功载荷；源结果随后不可使用。
    fn take() -> T
    fn unwrap() -> T
    fn unwrapOr(T fallback) -> T
    fn expect(String message) -> T
    // 转移整个结果并取出错误载荷；源结果随后不可使用。
    fn takeError() -> E
    fn error() -> E
    fn transform(T fn(T) mapper) -> Result<T, E>
    fn andThen(Result<T, E> fn(T) mapper) -> Result<T, E>
    // 取得下一项，由实现判断边界并维护游标状态。
    fn nextValue(T end, bool inclusive) -> Option<T>
    // 委托游标对象取得下一项。
    fn iterator(int64 index) -> Option<T>
  }

  trait NextValue {
    // 自定义区间的有状态前进协议。
  }

  struct Pair {
    // 从两个值复制构造键值对。
    static fn create(K first, V second) -> Pair<K, V>
    // 从二元组复制构造键值对。
    static fn create((K, V) value) -> Pair<K, V>
    // 将键值对的两个字段复制为二元组。
    fn toTuple() -> (K, V)
  }

  struct RawPtr {
    // 有元素类型及分配身份的原始指针；复制指针不复制元素，也不延长存储寿命。
  }

  struct BarePtr {
    // 保存逻辑地址及可追踪的分配身份，不记录元素类型或初始化状态。
    // 实现 p + elements；按静态元素大小偏移，不访问内存或检测运行时类型。
    fn leftAdd(int64 elements) -> BarePtr<T>
    // 实现 elements + p，与 p + elements 相同。
    fn rightAdd(int64 elements) -> BarePtr<T>
    // 实现 p - elements；按静态元素大小反向偏移。
    fn leftSub(int64 elements) -> BarePtr<T>
    // 实现 p - other，验证两者属于同一存活分配后返回完整元素距离。
    fn leftSub(BarePtr<T> other) -> int64
  }

  struct RawStorage {
    // 独占原始容量；备用槽位不默认构造 T，关闭时仅清理已初始化元素。
    static fn allocate(int64 capacity) -> RawStorage<T>
    fn capacity() -> int64
    fn pointer(int64 index) -> RawPtr<T>
    fn isInitialized(int64 index) -> bool
    fn close()
  }

  struct Box {
    // 独占堆上的一个值。默认构造为空，移动时转移所有权，离开作用域时自动释放。
    // 把一个值放入独占的堆盒。可复制的实参可按值传入，转移所有权时使用 move。
    static fn newBox(T value) -> Box<T>
    // 查询当前 Box 是否为空。
    fn isEmpty() -> bool
    // 复制盒中的值，要求 T 可复制。空盒触发断言。
    fn get() -> T
    // 消耗当前 Box 并释放堆存储。空盒触发断言。
    fn take() -> T
    // 销毁仍在盒中的值并释放堆存储。可以重复关闭。
    fn close()
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  trait IterNext {
    // 有状态迭代器接口；每次 next 消费一个元素。
  }

  struct Iter {
    // 持有惰性游标状态，按 Lepus 值语义复制时获得独立游标。
    // peek 迭代操作。
    fn peek() -> Option<T>
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
    // iterator 迭代操作。
    fn iterator(int64 index) -> Option<T>
    // count 迭代操作。
    fn count() -> int64
    // nth 迭代操作。
    fn nth(int64 index) -> Option<T>
    // last 迭代操作。
    fn last() -> Option<T>
    // all 迭代操作。
    fn all(bool fn(T) predicate) -> bool
    // any 迭代操作。
    fn any(bool fn(T) predicate) -> bool
    // find 迭代操作。
    fn find(bool fn(T) predicate) -> Option<T>
    // forEach 迭代操作。
    fn forEach(void fn(T) action)
  }

  struct IteratorValueState {
    // 将语言 Iterator 值保存为独立的惰性游标。
    // 从语言迭代协议读取下一项。
    fn next() -> Option<T>
    // 提供未知长度的剩余项估计。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterListState {
    // 列表值迭代状态，保留未消费的元素。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterRangeState {
    // 创建半开整数区间的惰性迭代器。
    // next 迭代操作。
    fn next() -> Option<int64>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterMapState {
    // IterMapState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<U>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterFilterState {
    // IterFilterState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterFilterMapState {
    // IterFilterMapState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<U>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterMapWhileState {
    // IterMapWhileState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<U>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterTakeWhileState {
    // IterTakeWhileState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterSkipWhileState {
    // IterSkipWhileState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterTakeState {
    // IterTakeState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterSkipState {
    // IterSkipState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterChainState {
    // IterChainState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterZipState {
    // IterZipState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<(T,U)>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterEnumerateState {
    // IterEnumerateState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<(int64,T)>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterStepState {
    // IterStepState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterFuseState {
    // IterFuseState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterInspectState {
    // IterInspectState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterCycleState {
    // IterCycleState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterScanState {
    // IterScanState 的惰性状态，仅在 next 时执行回调或消费来源。
    // next 迭代操作。
    fn next() -> Option<U>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterBufferState {
    // 缓存有限来源，保留来源状态以延长元素引用的有效期。
    // 读取下一项。 @return 下一项，耗尽返回 None。
    fn next() -> Option<T>
    // 返回剩余数量。 @return 相等的下界与上界。
    fn sizeHint() -> (int64,Option<int64>)
  }

  struct IterConstListState {
    // next 迭代操作。
    fn next() -> Option<T &const>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterMutListState {
    // next 迭代操作。
    fn next() -> Option<T &mut>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterSpanState {
    // 读取数组或 Span 的只读引用，来源必须覆盖游标生命周期。
    // next 迭代操作。
    fn next() -> Option<T &const>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterCharsState {
    // 按 Lepus 字符模型遍历字符串字节，持有独立字符串副本。
    // next 迭代操作。
    fn next() -> Option<char>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
  }

  struct IterRepeatState {
    // 惰性无限重复一个值，可配合 take 创建有限输出。
    // next 迭代操作。
    fn next() -> Option<T>
    // sizeHint 迭代操作。
    fn sizeHint() -> (int64, Option<int64>)
    // 读取下一块，耗尽时返回 None。
    fn next() -> Option<List<T>>
    // 返回剩余分块数的保守区间。
    fn sizeHint() -> (int64,Option<int64>)
  }

  trait Send {
    // 可跨任务传递的值标记接口；由编译器按字段/捕获自动推导。
  }

  trait Sync {
    // 可跨任务共享只读访问的值标记接口；由编译器按字段自动推导。
  }

  struct Arc {
    // 原子引用计数共享所有权，等价于关键字类型 `T &arc`。
    // 把值捕获为共享快照，返回持有新快照的强引用。
    static fn create(T value) -> Arc<T>
    // 查询句柄是否为空。
    fn isEmpty() -> bool
    // 增加一份强引用；普通赋值也采用相同的所有权语义。
    fn clone() -> Arc<T>
    // 在当前线程恢复独立的值副本；空句柄触发运行时错误。
    fn get() -> T
    // 创建可跨线程传递的弱引用。空强引用产生空弱引用。
    fn downgrade() -> Weak<T>
    // 释放当前强引用；最后一份强引用释放载荷。
    fn close()
  }

  struct Weak {
    // 弱引用，等价于关键字类型 `T &weak`；仅观察 Arc 载荷的存活状态。
    // 检查当前时刻是否已经失效；空句柄也视为失效。
    fn isExpired() -> bool
    // 原子地尝试取得强引用，失效时返回空 Arc。
    fn upgrade() -> Arc<T>
    // 释放当前弱引用。
    fn close()
  }

  struct Receive {
    // 通道接收结果：status 为零时 value 有效。
    // 本次接收是否成功。
    fn isReady() -> bool
  }

  struct Sender {
    // 通道发送端；复制发送端共享同一队列。
    // 阻塞发送，成功返回 READY。
    fn send(T value) -> int64
    // 尝试发送，不等待。
    fn trySend(T value) -> int64
    // 带超时发送，负一表示无限等待。
    fn sendFor(T value, int64 millis) -> int64
    // 关闭通道，后续接收先排空再返回 CLOSED。
    fn close()
  }

  // trait 实现标记
  impl Error for MessageError
  impl Try for Option
  impl TryMove for Option
  impl FromResidual for Option
  impl Try for Result
  impl TryMove for Result
  impl FromResidual for Result
  impl Add for BarePtr
  impl RightAdd for BarePtr
  impl Subtract for BarePtr
  impl Subtract for BarePtr
  impl Closeable for RawStorage
  impl Closeable for Box
  impl Iterator for Iter
  impl IterNext for IteratorValueState
  impl IterNext for IterListState
  impl IterNext for IterRangeState
  impl IterNext for IterMapState
  impl IterNext for IterFilterState
  impl IterNext for IterFilterMapState
  impl IterNext for IterMapWhileState
  impl IterNext for IterTakeWhileState
  impl IterNext for IterSkipWhileState
  impl IterNext for IterTakeState
  impl IterNext for IterSkipState
  impl IterNext for IterChainState
  impl IterNext for IterZipState
  impl IterNext for IterEnumerateState
  impl IterNext for IterStepState
  impl IterNext for IterFuseState
  impl IterNext for IterInspectState
  impl IterNext for IterCycleState
  impl IterNext for IterScanState
  impl IterNext for IterBufferState
  impl IterNext for IterConstListState
  impl IterNext for IterMutListState
  impl IterNext for IterSpanState
  impl IterNext for IterCharsState
  impl IterNext for IterRepeatState
  impl Drop for ReadGuard
  impl Drop for WriteGuard
  impl Send for Arc
  impl Sync for Arc
  impl !Send for ReadGuard
  impl !Send for WriteGuard
  impl !Sync for ReadGuard
  impl !Sync for WriteGuard
