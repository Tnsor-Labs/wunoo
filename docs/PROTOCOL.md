# Protocol, version 1

The code in `crates/wunoo-core/src/proto.rs` is the reference.

- **Transport:** QUIC over UDP, port 47474 by default, ALPN `wunoo/1`. A link on which nothing
  was heard for 25 seconds is lost. Computers keep it warm for phones, and between two phones the
  one that dialled does.
- **Without a network:** the same packets go over a Bluetooth connection (RFCOMM). Whoever can be reached
  offers a service with the id `8a6e2c1f-5b0d-4f53-9c67-77756e6f6f01`. Both sides begin with the eight
  bytes `wunoo`, 0, 0, 1; then come the packets, each after its length (`u16`, little-endian), none
  larger than 2048 bytes. `in_bluetooth` says beforehand how a device is called there, with its `name`
  and, if it knows it, its `address`. `here` tells the other one the `addrs` at which the sender is to be found, for
  as long as there is nothing but such a connection.
- **From outside:** `outside` tells a paired device the `addrs` at which the sender is to be found from the internet, and a
  `secret` of 32 bytes that only these two have, as hexadecimal digits. Without `addrs` there is no way in that is known, and an empty `secret` takes it back. Whoever calls from there chooses the 20
  bytes of the first connection id of QUIC so that they prove it: eight random bytes, and the first twelve of
  their BLAKE3 hash with the secret as its key. Whatever comes from outside without that gets no
  answer at all, not even one that QUIC gives by itself.
- **Slips:** each of the two can leave word for the other one as a mutable item of BEP 44 in the DHT of BitTorrent. The seed of its Ed25519 key is the BLAKE3
  hash of a byte, 1 for the one at home and 0 for the one that is out, and the day since 1970 as eight bytes, the highest first. The key of that hash is derived from the secret, with
  the context `wunoo 2027 where we leave word`. `seq` is the time in seconds. The text is a MessagePack map, encrypted as `board.rs` has it: `addrs`, `at` (the time) and `meets`. With
  `meets` the one at home looks for the slip of the other one, and sends something to each address there for 25 seconds, while the other one calls.
- **How the link is:** `beat` says nothing, and goes in datagrams. Whoever wants to know how often a
  link falls silent sends one every few milliseconds, and looks when the confirmations come.
- **Security:** TLS 1.3 with a certificate on both sides, post-quantum key exchange preferred.
  Certificates are self-signed; what counts is the key. Device id: base32 of the SHA-256 of
  the public key, 52 characters. An unpaired device can only ask to pair.
- **Discovery:** mDNS service `_wunoo._udp.local.`
- **Messages:** a little-endian `u32` length, then MessagePack with named fields. Unknown
  messages and fields are ignored, so versions can mix.
- **Pictures in messages:** covers, faces and the signs of programs. A device that says `names` in
  its `hello` does not get these themselves, if they are larger than 256 bytes, but their names: a
  zero byte and the first 16 bytes of their BLAKE3 hash. For those it does not know it opens a
  two-way stream and sends `pictures`, a list of names; they come back in that order, each after
  its length (`u32`), an empty one if it is not known any more. The news goes first.
- **How a device is doing:** `battery` with its `percent` and whether it is `charging`, also from
  laptops. `signal` is how well a phone hears its mobile network: 0 to 4 `bars`, and the `kind` as
  people call it, such as `5G`; an empty one takes it back. Each says so once it is connected, and
  whenever that changes.
- **What comes in:** `notification_posted`, `notification_removed` with its `key`, and back
  `notification_dismiss` and `notification_act`, for a button or a reply. Phones tell computers
  without being asked. A phone that wants to know says `news_ask`; whoever is asked first says
  again what is still there, as `silent`. Computers only tell while nobody is at them, and take
  all of it back when somebody is.
- **Files:** offered in a message, then one stream each. The receiver says from which byte to
  continue; a BLAKE3 hash closes the file. Names are cleaned and can never leave the
  download folder.
- **Files where they are:** `shares` says whether one lets the others look through `files`, and whether
  they may make `changes` to them. Then a two-way stream each asks for one thing, with its `place` in
  what is shared, separated by `/`, and `what`: `Folder` for all that is in one, `Find` for what has
  these `words` in its name below it, `Part` for `much` bytes of a file `from` there on, or `Small` for a
  JPEG of what is in it, at most `side` wide and high. The answer is a frame that says whether it is
  `allowed`, an `error` if there is one, or how large the file is (`size`). The bytes of a file or a
  picture follow it as they are, and what is in a folder as one list, packed with Deflate. Each folder has a `mark`: whoever sends
  the one it knows gets `same` if nothing has changed, and no list. The mark is the sum of the BLAKE3
  hashes of its entries, eight bytes of each, so whoever has changed one of them knows the new one.
- **Changing files:** over the same streams. `Change` makes something `New`, gives it another place
  (`Move`, `over` what is there or not), says how long a file is and when it was changed (`Set`), puts it
  into the bin (`Bin`), takes it out again (`Back`), or does away with it (`Remove`, which leaves it in the
  bin unless it was made from the other side a moment ago). `Copy` puts a part of a file into another one there,
  so that it does not go there and back: at most 16 MB at a time, and `size` says how much it was. Each comes with a `name` that nothing else
  has. If the link breaks before the answer is there the same is asked again, and what was already done
  under that name gets the same answer. That also says how the file is now (`entry`), and if something
  went wrong, `why`. `Write` is followed by pieces of a file in any order, each after a frame that says
  where it belongs (`at`) and how long it is (`much`). Each is answered once it is in the file. `Whole` is
  followed by all of a file, which takes the place of the old one in one step, and `Space` asks how much
  room there is. None of this reaches anything hidden, or anything outside of what is shared.
- **Copied files:** `copied_files` with an `id` says that some were copied, how many (`count`), and the
  `name` of the first. Whoever connects later is told so with `earlier`, and leaves its own clipboard
  alone. A `place` of `.copied/<id>` is all of them, and `.copied/<id>/<name>/…` what is in
  one: `Folder` and `Part` answer for those, whether or not anything is shared, and nothing else does.
  A `copied` picture that belongs to one of them says so with `of`.
- **Screens:** `screen_ask` with an id, which the other side answers by opening a two-way
  stream: a header with that id, then pictures, each after its length (`u32`), width and height
  (`u16`) and a byte of flags: 1 for one that stands alone, 2 for HEVC, which only those get who
  say `hevc` when they ask. All others are H.264. Both are in Annex B, with the colours of
  BT.709 unless the video says otherwise. 8 says that only the upper left quarter counts, half
  as wide and half as high: on thin links, for those who say `halves`. `screen_offer` invites to
  ask, which then needs no second yes. `screen_end` refuses or withdraws. Pictures nobody has
  asked for are refused.
- **When the link breaks:** if the header says `stays`, the screen goes on once there is another link
  between the two, within two minutes and without another question. Whoever shows it opens a stream there
  with the same id and `n`, the number of links that broke so far, and begins with a picture that stands
  alone. The stream before it is reset and stopped with code 1, as the viewer may not know of the new link
  yet: one that just ends says that there is nothing more to see. A viewer takes the stream with the highest `n`, and refuses the id once it has seen enough. A link
  that was closed with `bye` or `unpaired` was not broken.
- **When it stands still:** as long as a picture should have arrived and nobody says so, a `beat` follows
  it every 80 ms, in a datagram. Whatever comes back for that tells what got lost.
- **Cameras:** a device that has one it can lend says `camera` in its `hello`, and `lends` with `camera`
  whenever that changes, as one may be plugged into a computer. `camera_ask` is
  answered like `screen_ask`, with pictures or with `screen_end`. Its `app` is the program that
  wants to use the camera there, for the question; it is empty if somebody looks. If the link is
  lost while a camera is lent, whoever had it asks again when it is back, and within a minute
  that takes no second yes.
- **Microphones:** a device that has one it can lend says `microphone` in its `hello`. `mic_ask`, with
  the `app` that wants to record, is answered like `camera_ask`, but no pictures come on that stream.
  What the microphone hears comes as `sound` (see below) that says so with `mic`: it is numbered apart
  from what is played there, and both can be heard at once. `screen_sound` with the same id says that
  it begins, and whether anything is to be heard (`on`) or somebody there has muted it.
- **What fits:** the viewer returns a byte 4 for each picture that has arrived, with two `u32`:
  how many microseconds passed from its first byte to its last, and how many before that since
  the last one. It returns 5 for each it is done with, with how many it took (`u32`), and 2 to
  ask for one that stands alone. (Older versions return 3 and 1 instead of 4 and 5, and no
  times.) So whoever shows knows what the link carries, however far away the other side is and
  however often a radio pauses, and makes pictures that fit it: what one sees is always recent.
  A viewer that has had nothing to say for 40 ms returns 6. Otherwise many radios would fall
  asleep, and get what comes next a fifth of a second late. (Some do even so, see
  `ARCHITECTURE.md`.)
- **Using what is seen:** the shown device says with `screen_hands` whether it can be used by the
  one that sees it, and `screen_hands_ask` asks its owner to allow that. Then `screen_touch`,
  `screen_move` (in datagrams), `screen_fingers` (two at once), `screen_pull`, `screen_wheel`,
  `screen_type` and `screen_key` say
  what is done there. Places are in parts of the picture. A touch that ends says how fast it was
  (`vx`, `vy`, per second), as that is lost on the way. All of this only counts while that screen
  is shown, and only from the device it is shown to.
- **Hearing it:** the shown device says with `screen_sound` whether it is heard where it is seen
  (`on`), and whether it could be without anybody having to allow that there first (`may`).
  `screen_sound_ask` asks for it, or ends it. Then `sound` comes in datagrams, each with a part of
  20 ms: Opus, 48 kHz, stereo. Parts are numbered (`n`), and later ones have higher numbers, also
  those of a new beginning. An empty part begins a silence, in which only one more of them comes
  each second: otherwise nobody could tell a silent device from one that is gone. `before` is
  the part before that one: on thin links there are two in each packet, and once some got lost,
  each part comes twice for a while. How long parts wait until they are played is up to whoever
  plays them. The shown device is silent itself as long as somebody hears it: if nothing comes back
  for three seconds, it is heard there again, until something does.
- **Several devices at the same moment:** those that can say `along` in `hello`. `play_along` with a new
  `id` asks one to play what the asking device does. Nobody has to say yes there, as nothing of it is seen or
  heard elsewhere, but it says so for as long as it lasts, and either side ends it with `screen_end`. Once
  it is ready it says `plays_along`, and `sound` comes as above, but with `at`: when the first sample of that
  part is to be heard, in microseconds of the clock of the device it comes from. To know that clock,
  `time_ask` goes there in a datagram with the time `asked`, and `time` comes back at once with that
  and with the time `here`. That is done often at first and then every few seconds. `spare` in `time_ask` says by
  how many milliseconds the last parts came early enough. If that gets short for one of them, the device that
  plays gives all parts a later `at` from then on.
- **What can be done with a device:** each says so in `abilities`, once it is connected and
  whenever that changes: an `id`, the `name` for the button, a `sign` for its picture (`lock`,
  `unlock`, `sleep`, `off`, `light`, `app`; those that do not know one take that of `app`) or a
  `picture` of its own as PNG, and whether it is `on`. `sure` wants a second yes, `prove` the
  finger or the code of whoever holds the device that asks. `do` with the `id` does it. If that
  fails, `problem` says why.
- **The pointer:** those who say `pointer` draw it themselves, so that it never waits for a
  picture. `screen_pointer` says where it is, in datagrams. Its shapes come between the pictures,
  with 4 as the flags: their id (`u32`), the point that points (two `u16`) and a PNG.

## Group

`group` carries the members (id, name, kind, addresses, when they joined) and the removals
(id, when). Only a paired device is listened to. The receiver merges, keeps the later of
joining and removal, and passes on what was news to it. At most 64 members.

A device may hear of another one before that one has heard of it. It is refused there and tries again
for a day. If somebody pairs the two by hand meanwhile, by link or code, `hello` says `pairing`, and
they do as two that have never heard of each other.

## Pairing

**Link or QR:** `wunoo://pair?id=<device id>&s=<secret>&a=<address>&n=<name>`. The link fixes
the identity of the shown device, and the one-time secret proves the scanner saw it.

While it shows a link, a device also connects to the ones it has discovered nearby, and the
scanner uses that connection if it is there. This gets past firewalls that block incoming
connections, without weakening anything: an unpaired connection can still only ask to pair.

**Code:** for devices found on the network. Both sides show six digits derived from both keys
and two random values. The first value is committed to before the second is seen, so someone
in between cannot search for a matching code: one guess, one in a million.

**Two connections at once:** both devices may dial at the same moment, or one twice, when somebody
pairs them again just as it looks for the other by itself. Within three seconds of each other both
ends keep the same one: that dialled by the smaller id, or, if they are not paired and one side
dialled both, the one with the greater eight bytes of exported keying material (`wunoo which`).
What is said on the other one still counts.
